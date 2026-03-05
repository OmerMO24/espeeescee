// src/main.rs — entry point
//
// Runs single-threaded correctness checks, then benchmarks all three
// SPSC queue variants with threads pinned to separate cores.

use spsc_bench::{
    AtomicCachedQueue, AtomicQueue, MutexQueue, NUM_ITEMS, RING_SIZE, available_cores, bench,
    select_core_pair, smoke_test,
};

fn main() {
    println!("============================================================");
    println!("  SPSC Ring Buffer Benchmark");
    println!("============================================================");
    println!("  Ring size (power of 2) : {RING_SIZE}  (2^17)");
    println!("  Items to transfer      : {NUM_ITEMS}");
    println!();

    // ── core selection ──
    let cores = available_cores();
    let pair = select_core_pair(&cores);
    println!("  Available cores        : {}", cores.len());
    println!("  Consumer pinned to     : core {}", pair.consumer.id);
    println!("  Producer pinned to     : core {}", pair.producer.id);
    println!();

    // ── correctness (single-threaded) ──
    println!("--- Correctness (single-threaded smoke tests) ---");
    smoke_test::<MutexQueue>("MutexQueue");
    smoke_test::<AtomicQueue>("AtomicQueue");
    smoke_test::<AtomicCachedQueue>("AtomicCachedQueue");
    println!();

    // ── throughput benchmarks ──
    println!(
        "--- Throughput Benchmarks ({} M items) ---",
        NUM_ITEMS / 1_000_000
    );
    println!();

    let r1 = bench::<MutexQueue>("1. MutexQueue  (mutex-protected indices)", pair);
    let r2 = bench::<AtomicQueue>(
        "2. AtomicQueue (cache-line-aligned atomics, no caching)",
        pair,
    );
    let r3 = bench::<AtomicCachedQueue>(
        "3. AtomicCachedQueue (aligned + locally-cached remote index)",
        pair,
    );

    // ── summary ──
    println!("--- Summary ---");
    println!("  {:50} {:>10} {:>10}", "Queue", "M ops/s", "× Mutex");
    println!(
        "  {:50} {:>10.2} {:>10}",
        r1.name, r1.throughput_mops, "1.00"
    );
    println!(
        "  {:50} {:>10.2} {:>10.2}",
        r2.name,
        r2.throughput_mops,
        r2.throughput_mops / r1.throughput_mops
    );
    println!(
        "  {:50} {:>10.2} {:>10.2}",
        r3.name,
        r3.throughput_mops,
        r3.throughput_mops / r1.throughput_mops
    );
    println!();
    println!("============================================================");
}
