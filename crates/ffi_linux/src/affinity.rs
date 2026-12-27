//! CPU affinity of the calling thread: read which CPUs it can run on and pin it to just one.
//!
//! The kernel applies `sched_setaffinity` with identifier zero to the calling thread, not to the
//! process. The threads that this thread creates later inherit the mask. It does not reserve memory
//! nor block; it is used when mounting, not in the fast path. No `unsafe`: `rustix` does it.

use rustix::thread::{CpuSet, sched_getaffinity, sched_setaffinity};

use crate::Errno;

/// The CPUs on which a thread can run.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MaskCpu {
    item_set: CpuSet,
}

impl MaskCpu {
    /// A mask with a single CPU, or `None` if the number exceeds what the kernel supports.
    #[must_use]
    pub fn only(cpu: u32) -> Option<Self> {
        let item_index = usize::try_from(cpu).ok()?;
        if item_index >= CpuSet::MAX_CPU {
            return None;
        }
        let mut item_set = CpuSet::new();
        item_set.set(item_index);
        Some(Self { item_set })
    }

    /// A mask with these CPUs, or `None` when it would be empty.
    #[must_use]
    pub fn of(cpus: &[u32]) -> Option<Self> {
        let mut item_set = CpuSet::new();
        for cpu in cpus {
            let index = usize::try_from(*cpu).ok()?;
            if index < CpuSet::MAX_CPU {
                item_set.set(index);
            }
        }
        (item_set.count() > 0).then_some(Self { item_set })
    }

    /// `true` if the CPU is in the mask.
    #[must_use]
    pub fn includes(&self, cpu: u32) -> bool {
        usize::try_from(cpu).is_ok_and(|item_index| {
            item_index < CpuSet::MAX_CPU && self.item_set.is_set(item_index)
        })
    }

    /// The CPUs in the mask, from lowest to highest.
    pub fn cpus(&self) -> impl Iterator<Item = u32> + '_ {
        (0..CpuSet::MAX_CPU)
            .filter(|item_index| self.item_set.is_set(*item_index))
            .filter_map(|item_index| u32::try_from(item_index).ok())
    }
}

/// The CPUs on which the calling thread can run.
///
/// # Errors
/// Returns the system error if `sched_getaffinity` fails.
pub fn mask_of_thread() -> Result<MaskCpu, Errno> {
    let item_set = sched_getaffinity(None)?;
    Ok(MaskCpu { item_set })
}

/// Pins the calling thread to the CPUs in the mask. The threads it creates later inherit them.
///
/// # Errors
/// Returns the system error: `EINVAL` if none of the CPUs in the mask is available.
pub fn set_thread(mask: &MaskCpu) -> Result<(), Errno> {
    sched_setaffinity(None, &mask.item_set)
}

#[cfg(test)]
mod test_suite {
    use super::*;

    #[test]
    fn cpu_mask_contains_only_that_cpu() {
        let mask = MaskCpu::only(3).unwrap();
        assert!(mask.includes(3));
        assert!(!mask.includes(2));
        assert_eq!(mask.cpus().collect::<Vec<_>>(), vec![3]);
        assert!(MaskCpu::only(u32::MAX).is_none());
    }

    #[test]
    fn pins_and_restores_current_thread() {
        let original = mask_of_thread().unwrap();
        let first_entry = original.cpus().next().unwrap();
        set_thread(&MaskCpu::only(first_entry).unwrap()).unwrap();
        assert_eq!(
            mask_of_thread().unwrap().cpus().collect::<Vec<_>>(),
            vec![first_entry]
        );
        set_thread(&original).unwrap();
        assert_eq!(mask_of_thread().unwrap(), original);
    }
}
