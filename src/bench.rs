// src/bench.rs — Generic benchmark harness + single-threaded smoke tests
//
// Both functions are generic over any `Q: NewQueue`, so adding a fourth
// queue variant requires zero changes here.

use std::sync::{Arc, Barrier};
use std::time::Instant;

use crate::affinity::{CorePair, pin_current_thread};
use crate::queue::{NewQueue, RING_SIZE};

/// Number of items pushed through the queue in each benchmark run.
pub const NUM_ITEMS: i64 = 100_000_000;

/// Result of a single benchmark run.
#[derive(Debug, Clone)]
pub struct BenchResult {
    pub name: String,
    pub elapsed_secs: f64,
    pub throughput_mops: f64,
    pub latency_ns: f64,
}

impl std::fmt::Display for BenchResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(f, "  {}", self.name)?;
        writeln!(f, "    elapsed      : {:.3} s", self.elapsed_secs)?;
        writeln!(f, "    throughput   : {:.2} M ops/s", self.throughput_mops)?;
        write!(f, "    latency/item : {:.1} ns", self.latency_ns)
    }
}

// ---------------------------------------------------------------------------
// Throughput benchmark
// ---------------------------------------------------------------------------

/// Spawn a producer and consumer on separate pinned cores, push [`NUM_ITEMS`]
/// through the queue, and measure wall-clock time.
///
/// The consumer also checks every value for sequential correctness
/// (`assert_eq!`), which doubles as a data-race detector.
pub fn bench<Q: NewQueue + 'static>(name: &str, cores: CorePair) -> BenchResult {
    let q = Arc::new(Q::create());
    let barrier = Arc::new(Barrier::new(2));

    // --- consumer (separate thread, pinned) ---
    let q_con = Arc::clone(&q);
    let b_con = Arc::clone(&barrier);
    let consumer_core = cores.consumer;

    let consumer = std::thread::spawn(move || {
        pin_current_thread(consumer_core);
        b_con.wait();

        let mut expected: i64 = 0;
        while expected < NUM_ITEMS {
            if let Some(val) = q_con.pop() {
                assert_eq!(
                    val, expected as i32,
                    "DATA RACE / CORRECTNESS FAILURE at item {expected}: got {val}"
                );
                expected += 1;
            } else {
                std::hint::spin_loop();
            }
        }
    });

    // --- producer (current thread, pinned) ---
    pin_current_thread(cores.producer);
    barrier.wait();

    let start = Instant::now();

    let mut i: i64 = 0;
    while i < NUM_ITEMS {
        if q.push(i as i32) {
            i += 1;
        } else {
            std::hint::spin_loop();
        }
    }

    // Spin until the consumer has drained the queue.
    while q.read_idx_snapshot() != q.write_idx_snapshot() {
        std::hint::spin_loop();
    }

    let elapsed = start.elapsed();
    consumer
        .join()
        .expect("consumer panicked — possible data race!");

    let secs = elapsed.as_secs_f64();
    let result = BenchResult {
        name: name.to_string(),
        elapsed_secs: secs,
        throughput_mops: (NUM_ITEMS as f64 / secs) / 1_000_000.0,
        latency_ns: elapsed.as_nanos() as f64 / NUM_ITEMS as f64,
    };

    println!("{result}");
    println!();

    result
}

// ---------------------------------------------------------------------------
// Single-threaded smoke test
// ---------------------------------------------------------------------------

/// Fill the queue to capacity, drain it, then do interleaved push/pop rounds.
/// Panics (with a descriptive message) on any correctness violation.
pub fn smoke_test<Q: NewQueue>(name: &str) {
    let q = Q::create();
    let cap = RING_SIZE - 1; // one slot always unused

    // ── fill to capacity ──
    for i in 0..cap as i32 {
        assert!(q.push(i), "{name}: push failed at {i}");
    }
    assert!(!q.push(999), "{name}: push should fail when full");

    // ── drain and verify FIFO order ──
    for i in 0..cap as i32 {
        match q.pop() {
            Some(v) => assert_eq!(v, i, "{name}: wrong value at position {i}"),
            None => panic!("{name}: pop returned None at position {i}"),
        }
    }
    assert!(q.pop().is_none(), "{name}: queue should be empty");

    // ── interleaved push / pop ──
    for round in 0..3 {
        let base = round * 1000;
        for i in 0..500 {
            assert!(q.push(base + i));
        }
        for i in 0..500 {
            assert_eq!(q.pop(), Some(base + i));
        }
    }

    println!("  [PASS] {name}");
}
