// src/atomic_queue.rs — Lock-free SPSC queue (no local caching)
//
// `readIdx` and `writeIdx` each sit on their own 64-byte cache line, so
// there is no *false* sharing between them.  However every push must load
// `readIdx` (owned/modified by the consumer) and every pop must load
// `writeIdx` (owned/modified by the producer).  This *true* sharing causes
// one MESI shared→exclusive transition per operation on each line — roughly
// 3 cache misses per push+pop pair on modern x86.
//
// This corresponds to Rigtorp's `ringbuffer` (the unoptimised baseline).

use std::cell::UnsafeCell;
use std::sync::atomic::Ordering;

use crate::cache_line::CacheAlignedAtomic;
use crate::queue::{NewQueue, RING_MASK, RING_SIZE, SpscQueue};

pub struct AtomicQueue {
    data: UnsafeCell<Vec<i32>>,
    read_idx: CacheAlignedAtomic,  // consumer-owned
    write_idx: CacheAlignedAtomic, // producer-owned
}

// SAFETY: the SPSC contract (one pusher, one popper) ensures data-race
// freedom.  The two atomic indices provide the necessary synchronisation.
unsafe impl Sync for AtomicQueue {}
unsafe impl Send for AtomicQueue {}

impl NewQueue for AtomicQueue {
    fn create() -> Self {
        Self {
            data: UnsafeCell::new(vec![0i32; RING_SIZE]),
            read_idx: CacheAlignedAtomic::new(0),
            write_idx: CacheAlignedAtomic::new(0),
        }
    }
}

impl SpscQueue for AtomicQueue {
    #[inline]
    fn push(&self, val: i32) -> bool {
        let wi = self.write_idx.value.load(Ordering::Relaxed);
        let next = (wi + 1) & RING_MASK;

        // Always reads the *remote* readIdx — cross-core load every push.
        if next == self.read_idx.value.load(Ordering::Acquire) {
            return false;
        }

        // SAFETY: producer is the sole writer to `data[wi]` at this point;
        // the consumer will not read this slot until writeIdx advances.
        unsafe { (&mut *self.data.get())[wi] = val }
        // Release-store makes the write to `data[wi]` visible to the
        // consumer once it observes this new writeIdx.
        self.write_idx.value.store(next, Ordering::Release);
        true
    }

    #[inline]
    fn pop(&self) -> Option<i32> {
        let ri = self.read_idx.value.load(Ordering::Relaxed);

        // Always reads the *remote* writeIdx — cross-core load every pop.
        if ri == self.write_idx.value.load(Ordering::Acquire) {
            return None;
        }

        // SAFETY: consumer is the sole reader from `data[ri]` at this point;
        // the producer will not overwrite this slot until readIdx advances.
        let val = unsafe { (&mut *self.data.get())[ri] };

        // Release-store makes the slot available for re-use by the producer.
        self.read_idx
            .value
            .store((ri + 1) & RING_MASK, Ordering::Release);
        Some(val)
    }

    fn write_idx_snapshot(&self) -> usize {
        self.write_idx.value.load(Ordering::Relaxed)
    }
    fn read_idx_snapshot(&self) -> usize {
        self.read_idx.value.load(Ordering::Relaxed)
    }
}
