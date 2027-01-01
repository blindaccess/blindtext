//! Checks interleaved stereo mixing and pan change inside the callback.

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
    use crate::mix_probe::{Running, Setup};
    use crate::native_output::{
        Outcome, check_running, failure, new_gate, private_runtime, require, run_cycles, until,
    };
    use ffi_linux::AllocatorCounter;
    use ffi_pipewire::LibraryPipewire;
    use std::path::PathBuf;
    use std::sync::atomic::Ordering;
    use std::time::{Duration, Instant};

    // frames: the eight seconds of the gates and two of margin to close, at 48 kHz
    const CAPACITY_TRACE: usize = 480_000;
    // the full ring fills before connecting, without refilling in rt.
    const BLOCKS_SOURCE: usize = 4096;
    const LEAST_OF_PHASE: usize = 512;

    #[global_allocator]
    static ALLOCATOR: AllocatorCounter = AllocatorCounter;

    /// The files with which the script says that it linked the stream and heard each phase.
    struct Gates {
        linked: PathBuf,
        phase_a: PathBuf,
        phase_b: PathBuf,
    }

    impl Gates {
        fn new(cycle: u8) -> Outcome<Self> {
            let runtime = private_runtime()?;
            Ok(Self {
                linked: new_gate(&runtime, &format!("salida-enlazada-{cycle}"))?,
                phase_a: new_gate(&runtime, &format!("estereo-fase-a-{cycle}"))?,
                phase_b: new_gate(&runtime, &format!("estereo-fase-b-{cycle}"))?,
            })
        }
    }

    pub fn execute() -> Outcome {
        run_cycles(check_cycle)
    }

    /// The voice and the sounds change their sides in the middle, and nothing is lost.
    fn check_cycle(library: LibraryPipewire, cycle: u8) -> Outcome {
        let setup = Setup {
            channels: 2,
            blocks: BLOCKS_SOURCE,
            samples: BLOCKS_SOURCE * 256,
            trace_frames: CAPACITY_TRACE,
            first: [(1.0, -1.0), (1.0, 1.0)],
            changed: [(1.0, 1.0), (1.0, -1.0)],
            counts_all: true,
            phase_frames: None,
        };
        let gates = Gates::new(cycle)?;
        let running = Running::open(library, cycle, &setup)?;
        let limit = Instant::now() + Duration::from_secs(8);
        let pause = Duration::from_millis(5);
        until(limit, pause, "audio.plazo_estereo_pipewire", || {
            require(!running.shared.has_failed(), "audio.error_callback_estereo")?;
            check_running(&running.stream)?;
            Ok(are_phases_done(&running, &gates).then_some(()))
        })?;

        let done = running.close(cycle)?;
        let (before, after) = (done.frames_before, done.frames_after);
        analyze_trace(&done.trace, before).map_err(|()| failure("audio.traza_mezcla_invalida"))?;
        let all_consumed = done.copied == [(before + after) as u64; 2];
        require(all_consumed, "audio.consumo_estereo_invalido")?;
        let [voice, sounds] = done.copied;
        println!(
            "estereo nativo comprobado ciclo {cycle} fase_a {before} fase_b {after} voz_consumida {voice} sonidos_consumidos {sounds}"
        );
        Ok(done.tell(cycle)?)
    }

    /// Asks for the change once the script heard the first phase, and tells whether it heard both.
    fn are_phases_done(running: &Running, gates: &Gates) -> bool {
        let shared = &running.shared;
        if gates.linked.is_file() {
            shared.enabled.store(true, Ordering::Release);
        }
        if gates.phase_a.is_file() && shared.frames() >= LEAST_OF_PHASE {
            shared.request_change.store(true, Ordering::Release);
        }
        let is_changed = shared.applied.load(Ordering::Acquire)
            && shared.frames_since_change() >= LEAST_OF_PHASE;
        let is_measured = shared.life.callbacks() >= 4 && shared.life.is_measured();
        is_changed && is_measured && gates.phase_b.is_file()
    }

    fn analyze_trace(trace: &[f32], frame_of_change: usize) -> Result<(), ()> {
        let (frames, rest) = trace.as_chunks::<2>();
        let (before, after) = frames.split_at_checked(frame_of_change).ok_or(())?;
        let is_phase = |frames: &[[f32; 2]], expected: [f32; 2]| {
            let expected = expected.map(f32::to_bits);
            let is_exact = |frame: &[f32; 2]| frame.map(f32::to_bits) == expected;
            frames.len() >= LEAST_OF_PHASE && frames.iter().all(is_exact)
        };
        let is_right = rest.is_empty()
            && is_phase(before, [0.0625, 0.125])
            && is_phase(after, [0.125, 0.0625]);
        is_right.then_some(()).ok_or(())
    }

    #[cfg(test)]
    mod test_suite {
        use super::analyze_trace;
        #[test]
        fn validates_two_phases_and_rejects_gaps_and_reversed_channels() {
            let mut trace = Vec::new();
            for _ in 0..512 {
                trace.extend([0.0625, 0.125]);
            }
            for _ in 0..512 {
                trace.extend([0.125, 0.0625]);
            }
            assert!(analyze_trace(&trace, 512).is_ok());
            trace[10] = 0.0;
            assert!(analyze_trace(&trace, 512).is_err());
            trace[10] = 0.0625;
            trace[1024] = 0.0625;
            assert!(analyze_trace(&trace, 512).is_err());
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
