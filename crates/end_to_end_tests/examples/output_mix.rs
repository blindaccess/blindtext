//! Checks native mono mix and independent mute within the callback.

#[cfg(target_os = "linux")]
#[path = "support/callback_measurement.rs"]
mod callback_measurement;

#[cfg(target_os = "linux")]
#[path = "support/native_output.rs"]
mod native_output;

#[cfg(target_os = "linux")]
#[path = "support/mix_probe.rs"]
mod mix_probe;

#[cfg(target_os = "linux")]
mod linux {
    use crate::mix_probe::{Running, Setup, Shared};
    use crate::native_output::{
        Outcome, check_running, failure, link_gate, require, run_cycles, save_trace, until,
    };
    use ffi_linux::AllocatorCounter;
    use ffi_pipewire::LibraryPipewire;
    use std::sync::atomic::Ordering;
    use std::time::{Duration, Instant};

    // Covers four maximum callbacks of 4096 and shutdown margin without refilling in rt.
    const SAMPLES_SOURCE: usize = 65_536;
    const EPSILON: f32 = 1.0e-7;
    const LEAST_AFTER_MUTE: u64 = 2 * 128;
    /// What is mixed in each phase, whatever the control takes to go on.
    const PHASE_FRAMES: usize = 512;

    const SETUP: Setup = Setup {
        channels: 1,
        blocks: 256,
        samples: SAMPLES_SOURCE,
        trace_frames: SAMPLES_SOURCE,
        first: [(0.5, 0.0), (1.0, 0.0)],
        changed: [(0.0, 0.0), (1.0, 0.0)],
        counts_all: false,
        phase_frames: Some(PHASE_FRAMES),
    };

    #[global_allocator]
    static ALLOCATOR: AllocatorCounter = AllocatorCounter;

    pub fn execute() -> Outcome {
        run_cycles(check_cycle)
    }

    /// The voice is muted while the sounds go on, and both are consumed at the same pace.
    fn check_cycle(library: LibraryPipewire, cycle: u8) -> Outcome {
        let gate = link_gate(cycle)?;
        let running = Running::open(library, cycle, &SETUP)?;
        let mut asked_at = None;
        let limit = Instant::now() + Duration::from_secs(8);
        let pause = Duration::from_millis(5);
        until(limit, pause, "audio.plazo_mezcla_pipewire", || {
            require(!running.shared.has_failed(), "audio.error_callback_mezcla")?;
            check_running(&running.stream)?;
            let is_linked = gate.is_file();
            running.shared.enabled.store(is_linked, Ordering::Release);
            Ok(is_muted_enough(&running.shared, is_linked, &mut asked_at).then_some(()))
        })?;

        let done = running.close(cycle)?;
        analyze_trace(&done.trace, done.frames_before)
            .map_err(|()| failure("audio.traza_mezcla_invalida"))?;
        save_trace("BLINDTEXT_TRAZA_MEZCLA", cycle, &done.trace)?;
        let (mixed, post) = (done.frames_before, done.frames_after);
        let all_consumed = post > 0 && done.copied == [post as u64; 2];
        require(all_consumed, "audio.consumo_mezcla_post_mute_invalido")?;
        let [voice, sounds] = done.copied;
        println!(
            "mezcla nativa comprobada ciclo {cycle} mezcladas {mixed} post_mute {post} voz_consumida {voice} sonidos_consumidos {sounds}"
        );
        Ok(done.tell(cycle)?)
    }

    /// Asks for the mute after enough mixed samples, and tells whether enough muted ones came.
    fn is_muted_enough(shared: &Shared, is_linked: bool, asked_at: &mut Option<u64>) -> bool {
        let callbacks = shared.life.callbacks();
        if asked_at.is_none() && is_linked && shared.frames() >= PHASE_FRAMES {
            *asked_at = Some(callbacks);
            shared.request_change.store(true, Ordering::Release);
        }
        let two_more = asked_at.is_some_and(|asked| callbacks >= asked.saturating_add(2));
        let is_consumed = shared
            .copied()
            .into_iter()
            .chain([shared.frames_since_change() as u64])
            .all(|amount| amount >= LEAST_AFTER_MUTE);
        let is_muted = shared.applied.load(Ordering::Acquire) && is_consumed;
        is_muted && two_more && callbacks >= 4 && shared.life.is_measured()
    }

    /// Whether the samples are all the same amplitude, and there is one at least.
    fn is_level(samples: &[f32], amplitude: f32) -> bool {
        let is_near = |sample: &f32| (sample - amplitude).abs() <= EPSILON;
        !samples.is_empty() && samples.iter().all(is_near)
    }

    fn analyze_trace(trace: &[f32], index_silence: usize) -> Result<(), ()> {
        let (mixed, muted) = trace.split_at_checked(index_silence).ok_or(())?;
        let is_right = mixed.len() >= 512 && is_level(mixed, 0.15625) && is_level(muted, 0.125);
        is_right.then_some(()).ok_or(())
    }

    #[cfg(test)]
    mod test_suite {
        use super::{PHASE_FRAMES, SETUP, analyze_trace, is_muted_enough};
        use crate::mix_probe::ReceiverMix;
        use ffi_pipewire::ProcessAudio as _;
        use std::sync::atomic::Ordering;

        // The control asks for the mute late, and the sources still have samples for both phases.
        #[test]
        fn a_late_control_does_not_use_the_sources_up() {
            for cycle in [1, 2] {
                check_late_control(cycle);
            }
        }

        // The change comes after the measured callbacks, and what it reserves is seen all the same.
        fn check_late_control(cycle: u8) {
            let (mut receiver, shared, _sources) =
                ReceiverMix::with_sources(cycle, &SETUP).unwrap();
            shared.enabled.store(true, Ordering::Release);
            let mut asked_at = None;
            for block in 0..36 {
                receiver.execute_processing(&mut [0.0; 4096]);
                assert!(!shared.has_failed(), "{block}");
                assert!(block >= 19 || !shared.is_change_right(cycle == 1));
                if block >= 18 {
                    let _ = is_muted_enough(&shared, true, &mut asked_at);
                }
            }
            assert!(shared.applied.load(Ordering::Acquire));
            assert!(shared.is_change_right(cycle == 1));
            assert!(!shared.is_change_right(cycle != 1));
            assert!(shared.frames_since_change() >= PHASE_FRAMES);
            let consumed = shared.frames_since_change() as u64;
            assert_eq!(shared.copied(), [consumed; 2]);
        }

        #[test]
        fn allows_independent_mix_and_mute() {
            assert!(
                analyze_trace(
                    &[0.15625; 512]
                        .into_iter()
                        .chain([0.125; 256])
                        .collect::<Vec<_>>(),
                    512
                )
                .is_ok()
            );
        }
        #[test]
        fn needs_the_whole_mixed_stretch_before_the_mute() {
            for (mixed, accepted) in [(511, false), (512, true)] {
                let mut trace = vec![0.15625; mixed];
                trace.extend([0.125; 256]);
                assert_eq!(analyze_trace(&trace, mixed).is_ok(), accepted, "{mixed}");
            }
        }

        #[test]
        fn rejects_nan_in_both_segments() {
            let mut trace = vec![0.15625; 512];
            trace.extend([0.125; 256]);
            trace[0] = f32::NAN;
            assert!(analyze_trace(&trace, 512).is_err());
            trace[0] = 0.15625;
            trace[512] = f32::NAN;
            assert!(analyze_trace(&trace, 512).is_err());
        }

        #[test]
        fn rejects_early_index_invalid_sum_and_global_mute() {
            assert!(analyze_trace(&[0.125; 768], 512).is_err());
            assert!(analyze_trace(&[0.15625; 768], 512).is_err());
            assert!(
                analyze_trace(
                    &[0.15625; 512]
                        .into_iter()
                        .chain([0.0; 256])
                        .collect::<Vec<_>>(),
                    512
                )
                .is_err()
            );
            assert!(analyze_trace(&[0.15625; 768], 256).is_err());
        }
    }
}

#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    linux::execute()
}

#[cfg(not(target_os = "linux"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    Err("audio.prueba_mezcla_requiere_linux".into())
}
