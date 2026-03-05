// src/mutex_queue.rs — Mutex-protected SPSC ring buffer (baseline)
//
// Both the read and write indices are guarded by a single `Mutex`.  This is
// the simplest correct implementation but the slowest by far: every push and
// pop acquires a kernel-assisted lock, and cross-thread contention forces the
// OS scheduler to sleep/wake threads.

use std::cell::UnsafeCell;
use std::sync::Mutex;

use crate::queue::{NewQueue, RING_MASK, RING_SIZE, SpscQueue};

pub struct MutexQueue {
    data: UnsafeCell<Vec<i32>>,
    /// `(read_idx, write_idx)` — both protected by the same lock.
    indices: Mutex<(usize, usize)>,
}

// SAFETY: All mutable access is serialised through the Mutex.
unsafe impl Sync for MutexQueue {}
unsafe impl Send for MutexQueue {}

impl NewQueue for MutexQueue {
    fn create() -> Self {
        Self {
            data: UnsafeCell::new(vec![0i32; RING_SIZE]),
            indices: Mutex::new((0, 0)),
        }
    }
}

impl SpscQueue for MutexQueue {
    #[inline]
    fn push(&self, val: i32) -> bool {
        let mut g = self.indices.lock().unwrap();
        let (read_idx, write_idx) = *g;
        let next = (write_idx + 1) & RING_MASK;
        if next == read_idx {
            return false;
        }
        // SAFETY: exclusive access guaranteed by the mutex.
        unsafe { (&mut *self.data.get())[write_idx] = val }
        g.1 = next;
        true
    }

    #[inline]
    fn pop(&self) -> Option<i32> {
        let mut g = self.indices.lock().unwrap();
        let (read_idx, write_idx) = *g;
        if read_idx == write_idx {
            return None;
        }
        // SAFETY: exclusive access guaranteed by the mutex.
        let val = unsafe { (&*self.data.get())[read_idx] };
        g.0 = (read_idx + 1) & RING_MASK;
        Some(val)
    }

    fn write_idx_snapshot(&self) -> usize {
        self.indices.lock().unwrap().1
    }
    fn read_idx_snapshot(&self) -> usize {
        self.indices.lock().unwrap().0
    }
}
