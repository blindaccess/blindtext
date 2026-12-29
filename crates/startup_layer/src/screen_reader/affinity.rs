//! kernel CPU affinity (f11.029): pins the loop thread and the threads that wake it (bus and input,
//! and with `con-voz` also the voice worker) to one same CPU.
//!
//! waking a sleeping thread on another idle CPU forces that CPU out of idle; in the virtual machine
//! that costs about 110 µs. if the waker and the sleeper share a CPU, the CPU is already awake
//! because the notifier is running on it, and the wake-up costs about 4 µs. threads inherit the
//! mask of the thread that creates them: the assembly pins the loop thread before creating the
//! input and the bus (and the voice, with `con-voz`), and leaves it loose while pipewire creates
//! its audio thread, which is not ours. sharing a CPU has a cost: what runs on it does not run in
//! parallel; the measurement showed that with the voice inside, synthesis waits for the kernel and
//! the bus. decision: `docs/decisiones/0056-despertar-del-nucleo.md`.

use messages::speak_focus::CPU_CORE_NO_ALLOWED;

// Keep only the allowed performance cores. Any allowed core is better than none.
fn prefer_performance(permitted: Vec<u32>, performance: Option<&[u32]>) -> Vec<u32> {
    let Some(performance) = performance else {
        return permitted;
    };
    let preferred: Vec<u32> = permitted
        .iter()
        .copied()
        .filter(|cpu| performance.contains(cpu))
        .collect();
    if preferred.is_empty() {
        permitted
    } else {
        preferred
    }
}

/// failures when choosing the kernel CPU.
#[derive(Debug, Eq, PartialEq, thiserror::Error)]
pub enum ErrorAffinity {
    #[error("{}", CPU_CORE_NO_ALLOWED)]
    CpuNoAllowed,
}

/// the kernel CPU: the requested one if allowed, or by default the last allowed, which usually
/// serves fewer interrupts than the first. `None` if none is allowed.
///
/// # Errors
/// the requested CPU is not among those allowed.
pub fn choose_cpu(
    requested_entry: Option<u32>,
    permitted: impl IntoIterator<Item = u32>,
) -> Result<Option<u32>, ErrorAffinity> {
    let mut last_item = None;
    for cpu in permitted {
        if requested_entry == Some(cpu) {
            return Ok(Some(cpu));
        }
        last_item = last_item.max(Some(cpu));
    }
    match requested_entry {
        Some(_) => Err(ErrorAffinity::CpuNoAllowed),
        None => Ok(last_item),
    }
}

#[cfg(target_os = "linux")]
pub use linux::{Scheduling, SchedulingApplied};

#[cfg(target_os = "linux")]
mod linux {
    use std::error::Error;
    use std::path::Path;
    use std::time::Duration;

    use ffi_linux::{Errno, MaskCpu, mask_of_thread, request_portion_of_thread, set_thread};

    use super::{ErrorAffinity, choose_cpu, prefer_performance};
    use crate::screen_reader::configuration::{CoreAffinity, ReaderConfig};
    use crate::screen_reader::performance_cpus::{DEVICES, performance_cpus};

    /// the original mask of the loop thread and that of the kernel CPU.
    struct Affinity {
        original: MaskCpu,
        normalization_core: MaskCpu,
        cpu: u32,
        with_speech: bool,
        performance: Option<MaskCpu>,
    }

    /// what was applied to the loop thread and inherited by the input and the bus.
    #[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
    pub struct SchedulingApplied {
        /// the CPU they were pinned to, if they were pinned.
        pub cpu: Option<u32>,
        /// the CPU share requested, in microseconds; zero if none.
        pub portion_us: u64,
    }

    /// the affinity and the kernel share, which the assembly applies at three moments: before
    /// creating the voice, before creating the audio, and after.
    pub struct Scheduling {
        affinity: Option<Affinity>,
        portion_requested_us: u64,
        applied_item: SchedulingApplied,
    }

    impl Scheduling {
        /// reads the thread's mask and chooses the CPU; no affinity with `--affinity no`.
        ///
        /// # Errors
        /// the mask could not be read, or the requested CPU is not allowed.
        pub fn prepare(config: &ReaderConfig) -> Result<Self, Box<dyn Error>> {
            Ok(Self {
                affinity: prepare_affinity(config)?,
                portion_requested_us: config.portion_us,
                applied_item: SchedulingApplied::default(),
            })
        }

        /// before creating the voice: with `con-voz` it pins the thread, so the worker inherits it.
        ///
        /// # Errors
        /// the system rejected the mask.
        pub fn before_of_the_speech(&self) -> Result<(), Box<dyn Error>> {
            match &self.affinity {
                Some(affinity) if affinity.with_speech => {
                    Ok(set_thread(&affinity.normalization_core)?)
                }
                // The speech worker inherits the performance cores of a hybrid processor.
                Some(Affinity {
                    performance: Some(performance),
                    ..
                }) => Ok(set_thread(performance)?),
                _ => Ok(()),
            }
        }

        /// before creating the audio: pipewire's thread is born with the original mask.
        ///
        /// # Errors
        /// the system rejected the mask.
        pub fn before_of_audio(&self) -> Result<(), Box<dyn Error>> {
            match &self.affinity {
                Some(affinity) => Ok(set_thread(&affinity.original)?),
                None => Ok(()),
            }
        }

        /// after the audio: pins the loop thread and requests its share; the input and the bus,
        /// which are born later, inherit both.
        ///
        /// # Errors
        /// the system rejected the mask or the share for a reason other than a kernel without
        /// shares.
        pub fn after_of_audio(&mut self) -> Result<(), Box<dyn Error>> {
            if let Some(affinity) = &self.affinity {
                set_thread(&affinity.normalization_core)?;
                self.applied_item.cpu = Some(affinity.cpu);
            }
            if request_portion(self.portion_requested_us)? {
                self.applied_item.portion_us = self.portion_requested_us;
            }
            Ok(())
        }

        /// what was applied.
        #[must_use]
        pub const fn applied_item(&self) -> SchedulingApplied {
            self.applied_item
        }
    }

    /// the requested affinity, or `None` with `--affinity no` or with no allowed CPUs.
    fn prepare_affinity(config: &ReaderConfig) -> Result<Option<Affinity>, Box<dyn Error>> {
        let with_speech = match config.affinity {
            CoreAffinity::No => return Ok(None),
            CoreAffinity::Core => false,
            CoreAffinity::WithSpeech => true,
        };
        let original = mask_of_thread()?;
        let performance = performance_cpus(Path::new(DEVICES));
        let permitted: Vec<u32> = original.cpus().collect();
        let preferred = prefer_performance(permitted.clone(), performance.as_deref());
        // An explicit request may still name any allowed CPU.
        let candidates = if config.cpu_core.is_some() {
            &permitted
        } else {
            &preferred
        };
        let Some(cpu) = choose_cpu(config.cpu_core, candidates.iter().copied())? else {
            return Ok(None);
        };
        let performance = performance.and_then(|_| MaskCpu::of(&preferred));
        let normalization_core = MaskCpu::only(cpu).ok_or(ErrorAffinity::CpuNoAllowed)?;
        Ok(Some(Affinity {
            original,
            normalization_core,
            cpu,
            with_speech,
            performance,
        }))
    }

    /// requests this share for the calling thread; the ones it creates later inherit it. returns
    /// whether it was requested: zero requests nothing, and a kernel without its own shares rejects
    /// it with `EINVAL`.
    fn request_portion(microseconds: u64) -> Result<bool, Box<dyn Error>> {
        if microseconds == 0 {
            return Ok(false);
        }
        match request_portion_of_thread(Duration::from_micros(microseconds)) {
            Ok(()) => Ok(true),
            Err(Errno::INVAL) => Ok(false),
            Err(error) => Err(error.into()),
        }
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    #[test]
    fn without_request_selects_last_allowed_option() {
        assert_eq!(choose_cpu(None, [0, 1, 2, 3]), Ok(Some(3)));
        assert_eq!(choose_cpu(None, [5, 2]), Ok(Some(5)));
        assert_eq!(choose_cpu(None, []), Ok(None));
    }

    #[test]
    fn performance_cores_win_only_when_allowed() {
        let permitted = vec![0, 1, 6, 7];
        assert_eq!(
            prefer_performance(permitted.clone(), Some(&[0, 1, 2])),
            [0, 1]
        );
        assert_eq!(prefer_performance(permitted.clone(), Some(&[2])), permitted);
        assert_eq!(prefer_performance(permitted.clone(), None), permitted);
    }

    #[test]
    fn requested_setting_wins_when_allowed() {
        assert_eq!(choose_cpu(Some(1), [0, 1, 2, 3]), Ok(Some(1)));
        assert_eq!(
            choose_cpu(Some(7), [0, 1, 2, 3]),
            Err(ErrorAffinity::CpuNoAllowed)
        );
    }
}
