// src/queue.rs — SPSC queue trait + ring-buffer constants
//
// Every queue implementation imports this module for the shared interface
// and the compile-time ring geometry.

// ---------------------------------------------------------------------------
// Ring geometry (compile-time)
// ---------------------------------------------------------------------------

/// Closest power-of-two to 100 000.
pub const RING_SIZE: usize = 1 << 17; // 131_072

/// Bit-mask for cheap modular wrap: `idx & RING_MASK` ≡ `idx % RING_SIZE`.
pub const RING_MASK: usize = RING_SIZE - 1;

// Compile-time sanity — power-of-two is required for the mask trick.
const _: () = assert!(
    RING_SIZE.is_power_of_two(),
    "RING_SIZE must be a power of two"
);

// ---------------------------------------------------------------------------
// Traits
// ---------------------------------------------------------------------------

/// Minimal single-producer / single-consumer queue interface.
///
/// # Safety contract
///
/// * Exactly **one** thread may call [`push`](SpscQueue::push).
/// * Exactly **one** (possibly different) thread may call [`pop`](SpscQueue::pop).
/// * Violating this is **undefined behaviour** for the lock-free variants.
pub trait SpscQueue {
    /// Try to enqueue `val`.  Returns `false` if the queue is full.
    fn push(&self, val: i32) -> bool;

    /// Try to dequeue one item.  Returns `None` if the queue is empty.
    fn pop(&self) -> Option<i32>;

    /// Relaxed snapshot of the current write index (for drain-spin only).
    fn write_idx_snapshot(&self) -> usize;

    /// Relaxed snapshot of the current read index (for drain-spin only).
    fn read_idx_snapshot(&self) -> usize;
}

/// Factory trait so the benchmark harness can be generic over queue type
/// without requiring `Default`.
pub trait NewQueue: SpscQueue + Send + Sync + Sized {
    fn create() -> Self;
}
