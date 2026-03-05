// src/cached_queue.rs — Lock-free SPSC queue with locally-cached remote index
//
// This is the key optimisation from Erik Rigtorp's article.
//
// Cache-line layout (each row = one 64-byte line):
//
//   Line A (consumer-owned): [ readIdx  (atomic) | writeIdx_cached (plain) ]
//   Line B (producer-owned): [ writeIdx (atomic) | readIdx_cached  (plain) ]
//
// The plain `cached_remote` fields are only ever written by the owning
// thread, so they never cause coherency traffic.  The remote atomic is only
// loaded when the local cache says the queue *might* be full (producer) or
// empty (consumer).  Between those rare re-reads, every push/pop touches
// only its own cache line — coherency traffic drops by orders of magnitude.
//
// Reference: https://rigtorp.se/ringbuffer/

use std::cell::UnsafeCell;
use std::sync::atomic::Ordering;

use crate::cache_line::CacheAlignedAtomicWithLocalCache;
use crate::queue::{NewQueue, RING_MASK, RING_SIZE, SpscQueue};

pub struct AtomicCachedQueue {
    data: UnsafeCell<Vec<i32>>,
    /// Consumer-owned line: `readIdx` + locally-cached copy of `writeIdx`.
    read_side: UnsafeCell<CacheAlignedAtomicWithLocalCache>,
    /// Producer-owned line: `writeIdx` + locally-cached copy of `readIdx`.
    write_side: UnsafeCell<CacheAlignedAtomicWithLocalCache>,
}

// SAFETY: SPSC contract + atomic orderings ensure data-race freedom.
// The UnsafeCell fields are partitioned: the producer only mutates
// `write_side`, the consumer only mutates `read_side`.
unsafe impl Sync for AtomicCachedQueue {}
unsafe impl Send for AtomicCachedQueue {}

impl NewQueue for AtomicCachedQueue {
    fn create() -> Self {
        Self {
            data: UnsafeCell::new(vec![0i32; RING_SIZE]),
            read_side: UnsafeCell::new(CacheAlignedAtomicWithLocalCache::new(0)),
            write_side: UnsafeCell::new(CacheAlignedAtomicWithLocalCache::new(0)),
        }
    }
}

impl SpscQueue for AtomicCachedQueue {
    #[inline]
    fn push(&self, val: i32) -> bool {
        // SAFETY: only the producer thread ever accesses write_side.
        let ws = unsafe { &mut *self.write_side.get() };
        let wi = ws.value.load(Ordering::Relaxed);
        let next = (wi + 1) & RING_MASK;

        // ── Fast path: consult locally-cached readIdx ──
        if next == ws.cached_remote {
            // ── Slow path: refresh cache from the real atomic ──
            let rs = unsafe { &*self.read_side.get() };
            ws.cached_remote = rs.value.load(Ordering::Acquire);
            if next == ws.cached_remote {
                return false; // genuinely full
            }
        }

        // SAFETY: producer owns this slot until writeIdx advances.
        unsafe { (&mut *self.data.get())[wi] = val }
        ws.value.store(next, Ordering::Release);
        true
    }

    #[inline]
    fn pop(&self) -> Option<i32> {
        // SAFETY: only the consumer thread ever accesses read_side.
        let rs = unsafe { &mut *self.read_side.get() };
        let ri = rs.value.load(Ordering::Relaxed);

        // ── Fast path: consult locally-cached writeIdx ──
        if ri == rs.cached_remote {
            // ── Slow path: refresh cache from the real atomic ──
            let ws = unsafe { &*self.write_side.get() };
            rs.cached_remote = ws.value.load(Ordering::Acquire);
            if ri == rs.cached_remote {
                return None; // genuinely empty
            }
        }

        // SAFETY: consumer owns this slot until readIdx advances.
        let val = unsafe { (&*self.data.get())[ri] };
        rs.value.store((ri + 1) & RING_MASK, Ordering::Release);
        Some(val)
    }

    fn write_idx_snapshot(&self) -> usize {
        unsafe { (*self.write_side.get()).value.load(Ordering::Relaxed) }
    }
    fn read_idx_snapshot(&self) -> usize {
        unsafe { (*self.read_side.get()).value.load(Ordering::Relaxed) }
    }
}
