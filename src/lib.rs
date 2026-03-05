// src/lib.rs — crate root
//
// Module tree:
//
//   queue         – SpscQueue / NewQueue traits, ring constants
//   cache_line    – cache-line-aligned atomic wrappers
//   mutex_queue   – MutexQueue          (Mutex baseline)
//   atomic_queue  – AtomicQueue         (lock-free, no caching)
//   cached_queue  – AtomicCachedQueue   (lock-free, cached remote index)
//   affinity      – core enumeration + thread pinning
//   bench         – generic harness + smoke tests

pub mod queue;
pub mod cache_line;
pub mod mutex_queue;
pub mod atomic_queue;
pub mod cached_queue;
pub mod affinity;
pub mod bench;

// Convenience re-exports so callers can `use spsc_bench::*`.
pub use queue::{SpscQueue, NewQueue, RING_SIZE, RING_MASK};
pub use mutex_queue::MutexQueue;
pub use atomic_queue::AtomicQueue;
pub use cached_queue::AtomicCachedQueue;
pub use affinity::{CorePair, available_cores, select_core_pair, pin_current_thread};
pub use bench::{bench, smoke_test, BenchResult, NUM_ITEMS};
