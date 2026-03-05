// src/cache_line.rs — cache-line-aligned primitives
//
// These types ensure that the atomic indices used by the lock-free queues
// never share a 64-byte cache line with data owned by the other thread,
// which would cause *false sharing* and destroy throughput.

use std::sync::atomic::AtomicUsize;

/// An `AtomicUsize` pinned to the start of its own 64-byte cache line.
///
/// Used by [`AtomicQueue`](crate::atomic_queue::AtomicQueue) where each
/// index lives on a separate line but is still read cross-core on every
/// operation.
#[repr(C, align(64))]
pub struct CacheAlignedAtomic {
    pub value: AtomicUsize,
}

impl CacheAlignedAtomic {
    pub const fn new(v: usize) -> Self {
        Self {
            value: AtomicUsize::new(v),
        }
    }
}

/// An `AtomicUsize` **plus** a plain `usize` local cache, both guaranteed
/// to sit on the **same** 64-byte cache line.
///
/// The `cached_remote` field holds a stale-but-safe snapshot of the remote
/// thread's index.  Because it shares a line with the owning atomic, reading
/// it is free — no cross-core traffic.  The remote atomic is only re-read
/// when the local cache indicates the queue *might* be full or empty.
///
/// Used by [`AtomicCachedQueue`](crate::cached_queue::AtomicCachedQueue).
#[repr(C, align(64))]
pub struct CacheAlignedAtomicWithLocalCache {
    pub value: AtomicUsize,
    /// Stale copy of the *other* thread's index.
    /// Only mutated by the owning thread — never causes coherency traffic.
    pub cached_remote: usize,
}

impl CacheAlignedAtomicWithLocalCache {
    pub const fn new(v: usize) -> Self {
        Self {
            value: AtomicUsize::new(v),
            cached_remote: 0,
        }
    }
}

// Compile-time layout checks.
const _: () = assert!(
    std::mem::size_of::<CacheAlignedAtomic>() == 64,
    "CacheAlignedAtomic must occupy exactly one cache line"
);
const _: () = assert!(
    std::mem::size_of::<CacheAlignedAtomicWithLocalCache>() == 64,
    "CacheAlignedAtomicWithLocalCache must occupy exactly one cache line"
);
