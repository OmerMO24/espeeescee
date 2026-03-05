// src/affinity.rs — Core-affinity utilities
//
// Provides a clean, composable interface for:
//   • Enumerating available CPU cores.
//   • Selecting a pair of cores that are as "far apart" as possible
//     (maximising the chance they sit on different CCXs / NUMA nodes).
//   • Pinning the current thread to a specific core.

use core_affinity::CoreId;

/// A pair of physical cores to pin the producer and consumer to.
#[derive(Debug, Clone, Copy)]
pub struct CorePair {
    pub consumer: CoreId,
    pub producer: CoreId,
}

/// Return the full list of available [`CoreId`]s, or panic with a
/// descriptive message if the OS refuses to tell us.
pub fn available_cores() -> Vec<CoreId> {
    core_affinity::get_core_ids().expect("failed to enumerate CPU cores via sched_getaffinity")
}

/// Pick two cores that are as far apart as possible in the OS-reported
/// ordering.  On AMD (separate CCXs) and multi-socket systems the first
/// and last IDs tend to be on different physical clusters.
///
/// Falls back to the same core twice when only one is available (useful
/// for CI containers), but prints a warning.
pub fn select_core_pair(cores: &[CoreId]) -> CorePair {
    assert!(!cores.is_empty(), "no CPU cores available");

    if cores.len() == 1 {
        eprintln!(
            "warning: only 1 core available — producer and consumer will share core {}",
            cores[0].id
        );
        return CorePair {
            consumer: cores[0],
            producer: cores[0],
        };
    }

    CorePair {
        consumer: cores[0],
        producer: cores[cores.len() - 1],
    }
}

/// Pin the calling thread to `core`.  Panics on failure.
pub fn pin_current_thread(core: CoreId) {
    if !core_affinity::set_for_current(core) {
        panic!("failed to pin thread to core {}", core.id);
    }
}
