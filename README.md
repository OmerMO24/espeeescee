# spsc_bench

A bounded, wait-free, single-producer / single-consumer queue in Rust, plus a
benchmark suite comparing it with [`rtrb`](https://crates.io/crates/rtrb), the
standard library's bounded channel, and a mutex baseline.

```rust
let (mut tx, mut rx) = spsc_bench::channel::<u64>(1024);

std::thread::spawn(move || {
    for i in 0..1_000 {
        tx.push_spin(i).unwrap();
    }
});

for i in 0..1_000 {
    assert_eq!(rx.pop_spin(), Some(i));
}
```

## Design

- **Cached peer indices.** Each side keeps a private, possibly stale copy of
  the other side's index, and re-reads the shared atomic only when the queue
  looks full (producer) or empty (consumer).
- **No false sharing.** The two shared indices, and each handle's private
  state, each occupy their own 128-byte block. On x86-64 the spatial
  prefetcher pulls cache lines in 128-byte pairs, so 64 is not enough.
- **The compiler enforces SPSC.** `Producer` and `Consumer` are `Send` but not
  `Sync` or `Clone`, and take `&mut self`. A second producer does not compile.
- **Exact capacity, no wasted slot.** Free-running indices with a
  power-of-two buffer and an `AND` mask.
- **Release/Acquire only.** No `SeqCst`, no read-modify-write instructions;
  the push and pop fast paths compile to plain `mov`s on x86-64.

API: `try_push`, `push_spin`, `try_pop`, `pop_spin`, `peek`, `len`,
`is_empty`, `is_full`, `capacity`, `is_abandoned`. Experimental batch API:
`push_slice`, `push_iter`, `pop_slice`, `pop_batch`.

## Correctness

```sh
cargo test                                   # unit, integration, doc and compile-fail tests
cargo +nightly miri test                     # undefined behaviour and data races
```

The test suite covers edge-case capacities, zero-sized and over-aligned
types, exactly-once drops, panic safety of the batch API, model-based tests
against `VecDeque`, and cross-thread stress tests. CI also runs Miri across
multiple scheduler seeds and ThreadSanitizer.

## Benchmarks

```sh
cargo bench --bench spsc -- 0 2                       # consumer cpu, producer cpu
cargo bench --bench spsc -- 0 2 --only ours,rtrb      # subset of queues
cargo run --release --example batchbench -- 0 2       # batch API vs batch size
```

Pin the two threads to different physical cores (not hyperthread siblings).
For stable numbers, fix the CPU frequency (performance governor, turbo boost
off).

The suite measures throughput with plenty of slack (decoupled) and with a full
queue (bounded), warm and cache-cold round-trip time, and per-round-trip
latency percentiles timed with the TSC. Queues run in a balanced Latin-square
order, and results are medians across rounds.

Results on an AMD Ryzen 9 5900HS (Zen 3), performance governor, boost off,
cpu0 / cpu2:

| queue | decoupled Mops/s | bounded Mops/s | RTT warm ns | RTT cold ns | p50 | p99 | p99.9 | p99.99 |
|---|---|---|---|---|---|---|---|---|
| **this crate** | 358 | 360 | **115** | **131** | **160** | **250** | **1042** | 4107 |
| rtrb 0.4.1 | **410** | **382** | 126 | 223 | 170 | **250** | 1172 | **3636** |
| std `sync_channel` | 153 | 107 | 270 | 325 | 280 | 451 | 1543 | 5459 |
| `Mutex<VecDeque>` | 23 | 18 | 411 | 483 | 371 | 1623 | 2374 | 6702 |

Percentiles are per round trip, in ns, and include about 30 ns of timer
overhead. Above p99.9, OS noise on non-isolated cores dominates for every
queue.

What the numbers show:

- **Warm caches:** this crate and rtrb are within 10% on round-trip latency,
  and rtrb has higher throughput.
- **Cache-cold queue state:** this crate's round trip is about 40% faster
  (131 vs 223 ns; the same in repeated runs). About 25 ns of that is
  measured: each handle keeps its own copy of the buffer pointer, mask and
  capacity on its private cache line, so a cold operation touches one fewer
  line. The rest is not yet attributed.
- **Layout independence:** rtrb's warm round trip varied between builds
  (126–274 ns observed), depending on whether its small handles happened to
  share a cache line across threads. This crate's handles are 128-byte
  aligned, and its warm round trip stayed at 115–120 ns in every build.

Batched API (`examples/batchbench`): 874 Mops/s at batch size 256, 4.6x the
single-item throughput in the same harness.

`WORKLOG.md` has the full investigation.

## Layout

```
src/spsc.rs           the queue (and the experimental batch API)
src/cache_padded.rs   128-byte padding
tests/                integration tests
benches/spsc.rs       benchmark suite
examples/batchbench   batch-size sweep
WORKLOG.md            development log and measurements
```
