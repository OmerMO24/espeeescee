# Worklog

## 2026-11-26

Machine for all measurements: AMD Ryzen 9 5900HS (Zen 3, 8 cores / 16 threads,
one CCX, shared 16 MiB L3), laptop on AC power. Producer and consumer pinned to
cpu0 and cpu2 (different physical cores; cpu0/cpu1 and cpu2/cpu3 are SMT
siblings).

### 1. Review of v1

v1 had three queues (`MutexQueue`, `AtomicQueue`, `AtomicCachedQueue`),
`i32`-only, with a compile-time capacity of 2^17 and a throughput-only
benchmark.

Problems found:

- **Undefined behaviour in both lock-free queues, confirmed by Miri** (data
  race reported in each):
  - `AtomicQueue`: producer and consumer each created a `&mut Vec` to the whole
    buffer at the same time (`atomic_queue.rs:52` vs `:70`).
  - `AtomicCachedQueue`: the producer held a `&mut` to its whole index struct
    while the consumer atomically loaded a field of the same struct
    (`cached_queue.rs:60` vs `:75`).
- **Unsound API**: `push(&self)` / `pop(&self)` were safe methods on a `Sync`
  type, so safe code could push from two threads.
- "latency/item" was elapsed time / item count, i.e. inverse throughput, not
  latency.
- 64-byte padding (128 is needed on x86-64 because of the L2 spatial
  prefetcher), one slot always wasted, no tests, CI or docs.

### 2. Rewrite

- `channel::<T>(capacity) -> (Producer<T>, Consumer<T>)`, the same shape as
  `std::sync::mpsc::sync_channel`. Handles are `Send`, not `Sync`, not
  `Clone`, and take `&mut self`, so SPSC misuse does not compile
  (`compile_fail` doctests verified to fail for the intended reason).
- Generic `T`, runtime capacity honoured exactly (buffer rounded up to a power
  of two internally).
- Free-running `usize` indices with an `AND` mask: no wasted slot, wrap past
  `usize::MAX` tested.
- Each side keeps its own index and a cached copy of the peer index in its
  handle; the peer atomic is read only when the cache says full or empty.
- `head` / `tail` on separate 128-byte blocks; slot buffer aligned and padded
  to 128 bytes.
- API: `try_push` (returns the value on full), `push_spin` / `pop_spin`
  (busy-wait; return instead of hanging if the other side is dropped),
  `try_pop`, `peek`, `len`, `is_empty`, `is_full`, `capacity`, `is_abandoned`.
- Release/Acquire only, no `SeqCst`, no RMW. Checked the assembly: push and pop
  fast paths are plain `mov`s with no `lock` prefix or fence.

### 3. Verification

- 16 integration tests (edge-case capacities, ZSTs, over-aligned types, drop
  counting, abandonment, a model-based test against `VecDeque`, cross-thread
  stress tests with sequence checks), 3 unit tests, 5 doctests (3 of them
  `compile_fail`).
- Miri with `-Zmiri-strict-provenance`: clean. Threaded tests across 16
  scheduler seeds: clean.
- ThreadSanitizer: clean.
- Clippy pedantic and rustfmt: clean.
- CI (`.github/workflows/ci.yml`): tests on Linux and macOS, lint, Miri, TSan.
  Not yet run on GitHub.

### 4. Benchmark environment

Built `examples/quickbench.rs` (since removed; see section 9): 20M `u64`s through a capacity-4096 queue, one
warmup, N timed runs, prints min / median / max and spread.

| Run | Governor / EPP / boost | Median Mops/s | stddev/mean | Pattern |
|---|---|---|---|---|
| A | performance / performance / on (cpu0 only verified) | 133.7 | 3.0% | flat, a few fast outliers |
| B | powersave / power / on | 139.3 | 4.0% | **steps down ~9% at run 16 and stays down** |
| C | powersave / power / off | 134.9 | 2.9% | drifts upward |
| D | powersave / power / off (repeat) | 134.1 | 1.9% | flat |
| E | producer performance, consumer power / off | 133.3 | 2.7% | flat, 2 fast outliers |
| F | performance on all cores / off | 128.6 | 2.6% (1.5% without one outlier) | flat; middle 50% within 1.4% |

Findings:

- Boost causes the step-down (laptop short-term power budget running out).
  Boost off removes it.
- `power-profiles-daemon` (profile `power-saver`) kept resetting the governor
  and EPP. `powerprofilesctl set performance` fails while boost is off, because
  the daemon tries to write each policy's `boost` file and the kernel returns
  `EINVAL`.
- In nushell, `sudo tee /sys/.../cpu*/...` only reached cpu0; running the loop
  inside `bash -c` fixed it.
- Fast outliers appear in every configuration, so they are not a frequency
  effect (see section 5).

**Benchmark configuration:** `power-profiles-daemon` stopped, `performance`
governor on all cores, boost off.

### 5. Comparison with rtrb (stock 0.4.1)

quickbench, both queues through the same `try_push` / `try_pop` loop,
alternating run by run:

- As shipped: ours 137.0, rtrb 171.1 Mops/s (60 runs). rtrb won every run.

Experiments (scratch copy; the repo and rtrb were left untouched):

| Experiment | ours | rtrb | Conclusion |
|---|---|---|---|
| rtrb runs first | 133.4 | 176.4 | not an ordering effect |
| `cold_path` hints removed | 136.2 | 173.1 | not branch layout |
| slot buffer not 128-aligned | 137.1 | 174.0 | not buffer alignment |
| handles boxed and padded | 195.1 | 295.2 | big change for both (see below) |

- Spin counts: the producer essentially never finds the queue full; the
  consumer finds it empty 0.06–0.07 times per item (ours) vs 0.02–0.03 (rtrb).
  The producer is the bottleneck.
- Assembly: rtrb's push executes *more* instructions than ours (2x-capacity
  wrap logic).
- `perf stat` (handles padded), per item, both threads:

  | | instructions | cycles | IPC | branch misses |
  |---|---|---|---|---|
  | ours | 31.6 | 35.8 | 0.88 | 0.086 |
  | rtrb | 51.3 | 23.5 | 2.18 | 0.038 |

- Cache lines filled from another core (`ls_dmnd_fills_from_sys.int_cache`):
  ours 0.41 per item, rtrb 0.20. The floor is about 0.125 (eight `u64`s per
  64-byte line).
- Refresh counters: our consumer reloads `tail` 0.074 times per item, rtrb's
  0.036.
- Adding dummy consumer work per item (multiply rounds):

  | Work | ours | rtrb |
  |---|---|---|
  | 0 (rebuilt) | 371.8 median, bimodal 200–447 | 296.0 |
  | 1 | 312.6 | 320.6 |
  | 2 | 312.5 | 344.1 |
  | 4 | 204.1 | 221.1 |

**Conclusion:** with no work per item, throughput is set by how often the
consumer catches up with the producer. Each catch-up moves cache lines between
the cores. A slightly slower consumer (rtrb's extra arithmetic, a boxed handle,
dummy work) raises throughput. With any consumer work, the two queues are
roughly equal.

### 6. Handle alignment

Added a zero-sized `_align: CachePadded<()>` field to `Producer` and
`Consumer`, so each handle is 128-aligned and exactly 128 bytes wherever it is
stored. Compile-time asserts and a test (struct, `Box`, thread closure) cover
it.

- As shipped, this did **not** change quickbench: ours 137.6 / 138.5, rtrb
  181.9 / 178.5. My earlier claim that false sharing on the handles explained
  the gap was wrong.
- Separating boxing from padding:

  | Harness variant | ours | rtrb |
  |---|---|---|
  | both handles boxed, no padding | 201.9 | 296.3, but **min 24.4** (false-sharing collapse) |
  | boxed and padded | 198.4 | 295.7 (min 264.1) |
  | only producer handle boxed | 138.5 | 198.8 |
  | only consumer handle boxed | 164.7 | 304.9 |

- Our consumer handle on the stack: 0.206 refreshes per item, 138 Mops/s.
  Boxed: 0.075 refreshes per item, 202 Mops/s. The extra pointer dereference
  slows the consumer and reduces catch-ups.
- The alignment does prevent real failures: rtrb's two 24-byte handles in
  neighbouring heap allocations collapsed to 24 Mops/s in one run. Ours never
  collapsed in any configuration.

### 7. Benchmark suite (`benches/spsc.rs`)

The method follows a widely used C++ SPSC benchmark: decoupled throughput (cap
2^21, 2M items), bounded throughput (cap 2^16, 50M items), both with a
4096-item prefill; warm RTT (2M round trips); cold RTT (262,144 queue pairs of
capacity 8); a balanced Latin-square run order; min / median / max over
rounds. Added: per-round-trip TSC timing (lfence-fenced `rdtsc` / `rdtscp`,
calibrated against `Instant`) for latency percentiles. Queues: ours, rtrb,
`std::sync::mpsc::sync_channel`, `Mutex<VecDeque>`. Run:
`cargo bench --bench spsc -- 0 2`.

Results (medians of 4 rounds; percentiles pool 8M round trips and include the
30 ns timer overhead):

| queue | decoupled Mops/s | bounded Mops/s | RTT warm ns | RTT cold ns | p50 | p99 | p99.9 | p99.99 | max |
|---|---|---|---|---|---|---|---|---|---|
| ours | 352.1 | 334.7 | 120 | 130 | 160 | 260 | 1012 | 3416 | 148162 |
| rtrb | 380.2 | 385.0 | 217 | 221 | 291 | 411 | 1433 | 4088 | 197343 |
| std-sync-channel | 151.2 | 125.3 | 252 | 317 | 260 | 441 | 1553 | 4108 | 200028 |
| mutex-vecdeque | 23.1 | 13.6 | 519 | 466 | 391 | 2004 | 2455 | 6051 | 177206 |

Attribution check (RTT tests only, all four handles boxed and padded in the
harness):

| | stack handles | boxed + padded |
|---|---|---|
| rtrb | 217 | 120 |
| ours | 120 | **168** |

- Our RTT advantage comes from handle alignment: rtrb's small handles, created
  together on one stack, share cache lines across threads. Once protected,
  rtrb matches ours.
- **Open:** boxing our already-aligned handles raises our RTT to 168 ns,
  consistently. Cause unknown.
- p99.99 (3–6 µs) and max (150–200 µs) are similar for every queue: OS noise
  on non-isolated cores. Cleaner tails would need `isolcpus` / `nohz_full`.

### 8. Batched push / pop (experimental)

New methods in `src/spsc.rs`, marked experimental in their docs:

- `Producer::push_slice(&[T]) -> usize` (`T: Copy`): at most two `memcpy`s and
  one `Release` store per batch.
- `Producer::push_iter(impl IntoIterator<Item = T>) -> usize`: any `T`. The
  iterator is only advanced while there is room, so no item is lost.
- `Consumer::pop_slice(&mut [T]) -> usize` (`T: Copy`).
- `Consumer::pop_batch(max, FnMut(T)) -> usize`: any `T`. A drop guard hands
  back every item already moved out, even if the callback panics, so nothing
  is dropped twice.
- Each batch reloads the peer index at most once (only if the cached view is
  too small) and stores its own index once.

Tests (`tests/batch.rs`, 10 tests): wrap-around, partial batches, interop with
the single-item API, no over-pull from iterators, ZSTs, drop counting, panic
safety, a model test mixing all operations against `VecDeque`, and
cross-thread stress tests with random batch sizes. Miri clean, including 16
seeds on the threaded tests.

`examples/batchbench.rs`: 20M `u64`, cap 4096, median of 5 runs, Mops/s.
Single-item baselines in this harness: ours 186.1, rtrb 245.0.

| batch | ours slice | ours iter | rtrb chunk |
|---|---|---|---|
| 1 | 182.6 | 326.8 | 196.0 |
| 2 | 144.0 | 499.1 | 330.4 |
| 4 | 332.8 | 714.3 | 581.1 |
| 8 | 574.8 | 376.9 | 379.1 |
| 16 | 434.8 | 456.8 | 435.0 |
| 32 | 549.3 | 577.4 | 526.9 |
| 64 | 669.1 | 737.2 | 683.6 |
| 128 | 728.9 | 835.6 | 798.4 |
| 256 | 816.6 | 878.7 | 861.0 |

- Batching gives up to 4.7x the single-item throughput (879 vs 186).
- `ours iter` and `rtrb chunk` are close from batch 8 up; ours is ahead at
  batch sizes 1–4.
- Two harness/implementation fixes along the way:
  - The first `ours slice` adapter zeroed a 2 KB staging buffer on every call
    (24 Mops/s at batch 1). Staging buffers are now persistent.
  - `push_slice` / `pop_slice` always made two `memcpy` calls, the second
    usually zero-length. The second copy now happens only when the batch
    wraps: batch 1 went from 122 to 183, batch 256 from 791 to 817.
- Small slices still pay one `memcpy` call per batch, so `push_iter` is
  faster below about 8 items.
- The dip at batch 8 for `ours iter` and `rtrb chunk` (both ~377) is not
  explained. It is probably the same catch-up dynamic as section 5.

### 9. Cleanup for pushing

- Removed `examples/quickbench.rs` (the CPU-settings diagnostic) and all
  `/sys` reading from `benches/spsc.rs`. The benchmark conditions now live in
  the README instead of the output.
- Thread pinning in the suite is best-effort (one warning instead of a panic),
  so it also runs where pinning is unsupported (macOS).
- The suite prints two aligned tables: throughput, and round-trip latency with
  percentiles.
- Rewrote the README: design, API, how to test and benchmark, results table
  with conditions, and the handle-alignment explanation for the rtrb latency
  gap.

### 10. Resume run and corrections

Same conditions as before (power-profiles-daemon stopped, performance
governor on all cores, boost off, cpu0 / cpu2), on the pushed commit.

| queue | decoupled | bounded | RTT warm | RTT cold | p50 | p90 | p99 | p99.9 | p99.99 | max |
|---|---|---|---|---|---|---|---|---|---|---|
| ours | 358.1 | 360.4 | 115 | 131 | 160 | 190 | 250 | 1042 | 4107 | 35321 |
| rtrb | 410.0 | 381.9 | 126 | 223 | 170 | 190 | 250 | 1172 | 3636 | 42383 |
| std-sync-channel | 152.8 | 106.5 | 270 | 325 | 280 | 371 | 451 | 1543 | 5459 | 179230 |
| mutex-vecdeque | 22.6 | 18.2 | 411 | 483 | 371 | 591 | 1623 | 2374 | 6702 | 247118 |

Batch sweep: ours single 191.3, rtrb single 257.1; at batch 256, ours iter
874.4, rtrb chunk 868.1, ours slice 809.4 Mops/s. Same shape as section 8.

**Correction:** the "45% lower warm RTT than rtrb" from section 7 does not
reproduce. rtrb's warm RTT depends on where its handles land on the stack,
which changes between builds: 217, 126 and 274 ns in different builds,
with rtrb's code unchanged. Ours stayed at 115–120 ns in every build. The
robust differences are cold RTT and layout independence.

Cold-RTT experiment (scratch copy; rtrb untouched): ours modified to read the
buffer pointer, mask and capacity from the shared header instead of the
handle's copies, as rtrb does.

| build | ours cold | rtrb cold | ours warm | rtrb warm |
|---|---|---|---|---|
| baseline | 136 | 234 | 116 | 274 |
| shared-header variant | 161 | 234 | 117 | 127 |

The handle-local copies are worth about 25 ns of the ~98 ns cold gap. The
remaining ~73 ns is not attributed.

README results and explanation updated to match.

### Open items

- Explain the 168 ns RTT with boxed handles.
- Attribute the remaining ~73 ns of the cold-RTT gap against rtrb.
- rtrb leads bounded/decoupled throughput by 8–15%; not yet investigated.
- Batching: the batch-8 dip; small-slice `memcpy` overhead; batch tests in
  the main benchmark suite.
- README with results; resume bullets.
- Nothing committed yet.
