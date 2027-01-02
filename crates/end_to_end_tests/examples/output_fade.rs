//! Checks the native cut fade across the full callback trace.

#[cfg(target_os = "linux")]
#[path = "support/callback_measurement.rs"]
mod callback_measurement;

#[cfg(target_os = "linux")]
#[path = "support/native_output.rs"]
mod native_output;

#[cfg(target_os = "linux")]
mod linux {
    use crate::callback_measurement::MeasurementCallback;
    use crate::native_output::{
        Life, Outcome, Source, Trace, close_output, failure, link_gate, open_output, open_source,
        require, run_cycles, save_trace, until,
    };
    use ffi_linux::AllocatorCounter;
    use ffi_pipewire::{
        ConfigurationOutput, LibraryPipewire, ProcessAudio, StateOutput, StreamOutput,
    };
    use infrastructure_audio::ProcessorAudio;
    use std::path::Path;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::thread::{self, ThreadId};
    use std::time::{Duration, Instant};

    const CAPACITY_TRACE: usize = 65_536;
    const SAMPLES_FADE: usize = 96;
    const SAMPLES_NEW: usize = 192;
    /// What sounds before the cut and after it, in as many callbacks as it needs.
    const SAMPLES_BEFORE: usize = 512;
    const SAMPLES_AFTER: usize = 512;
    const EPSILON: f32 = 1.0e-7;
    const PAUSE: Duration = Duration::from_millis(5);

    #[global_allocator]
    static ALLOCATOR: AllocatorCounter = AllocatorCounter;

    #[derive(Default)]
    struct Counters {
        enabled: AtomicBool,
        /// The voice has been cut, so what waited goes on.
        cut_done: AtomicBool,
        samples: AtomicU64,
        /// A sample out of range or a full trace.
        error: AtomicBool,
        life: Life,
    }

    struct ReceiverFade {
        processor: ProcessorAudio<64>,
        counters: Arc<Counters>,
        trace: Arc<Trace>,
        thread_control: ThreadId,
        cycle: u8,
        measurement: MeasurementCallback,
    }

    impl ProcessAudio for ReceiverFade {
        fn execute_processing(&mut self, output_result: &mut [f32]) {
            let mut _guard_measurement = self.measurement.guard_unwind();
            // The link may take a while: keep samples and measure only active callbacks. After the
            // first ones, the samples also wait for the cut, however late the control thread asks it.
            let waits_for_cut = self.trace.len() >= SAMPLES_BEFORE
                && !self.counters.cut_done.load(Ordering::Acquire);
            if waits_for_cut || !self.counters.enabled.load(Ordering::Acquire) {
                output_result.fill(0.0);
                return;
            }
            _guard_measurement = self
                .measurement
                .before_of_process(&self.counters.life.measurement, self.cycle == 1);
            ProcessAudio::execute_processing(&mut self.processor, output_result);
            let is_valid = output_result
                .iter()
                .all(|sample| sample.is_finite() && sample.abs() <= 0.125);
            let is_kept = self.trace.write(output_result);
            if !is_valid || !is_kept {
                self.counters.error.store(true, Ordering::Relaxed);
            }
            let samples = output_result.len() as u64;
            self.counters.samples.fetch_add(samples, Ordering::Relaxed);
            self.counters.life.note_callback();
        }
    }

    impl Drop for ReceiverFade {
        fn drop(&mut self) {
            self.counters.life.note_drop(self.thread_control);
        }
    }

    pub fn execute() -> Outcome {
        run_cycles(check_cycle)
    }

    fn check_cycle(library: LibraryPipewire, cycle: u8) -> Outcome {
        let counters = Arc::new(Counters::default());
        let trace = Arc::new(Trace::new(CAPACITY_TRACE));
        let (mut source, processor) = open_source::<64>(128, &[0.0625; 4096])?;
        let gate = link_gate(cycle)?;
        let receiver = ReceiverFade {
            processor: processor.with_fade_cutoff(SAMPLES_FADE)?,
            counters: Arc::clone(&counters),
            trace: Arc::clone(&trace),
            thread_control: thread::current().id(),
            cycle,
            measurement: MeasurementCallback::default(),
        };
        let config = ConfigurationOutput::new(48_000, 128 * u32::from(cycle), 4096)?;
        let stream = open_output(library, config, receiver, cycle)?;
        let resumed_at = wait_and_cut(&stream, &gate, &counters, &trace, &mut source)?;
        let closed = close_output(stream, &counters.life)?;
        drop(source);
        check_trace(&counters, &trace.samples(), resumed_at, cycle)?;
        Ok(closed.finish(cycle, &counters.life, &counters.samples)?)
    }

    /// The callbacks ended well, and what they gave is the old audio, both ramps and the new one.
    fn check_trace(counters: &Counters, samples: &[f32], resumed_at: usize, cycle: u8) -> Outcome {
        check_callback(counters)?;
        save_trace("BLINDTEXT_TRAZA_FUNDIDO", cycle, samples)?;
        analyze_trace(samples, resumed_at)
            .map_err(|()| failure("audio.fundido_nativo_invalido"))?;
        println!("fundido nativo comprobado ciclo {cycle} salida 96 entrada 96 nuevas 192");
        Ok(())
    }

    fn check_callback(counters: &Counters) -> Result<(), std::io::Error> {
        let failed = counters.error.load(Ordering::Acquire);
        require(!failed, "audio.capacidad_o_buffer_callback")
    }

    /// Cuts after the first samples, and waits for the ones that give the new audio. Returns
    /// where the trace goes on after the cut.
    fn wait_and_cut(
        stream: &StreamOutput<ReceiverFade>,
        gate: &Path,
        counters: &Counters,
        trace: &Trace,
        source: &mut Source<64>,
    ) -> Outcome<usize> {
        let limit = Instant::now() + Duration::from_secs(8);
        until(limit, PAUSE, "audio.plazo_enlace_pipewire", || {
            check_callback(counters)?;
            let is_linked = gate.is_file();
            if is_linked {
                counters.enabled.store(true, Ordering::Release);
            }
            Ok((is_linked && trace.len() >= SAMPLES_BEFORE).then_some(()))
        })?;
        source.control.cut_off()?;
        source.fill(&[0.03125; SAMPLES_NEW])?;
        let minimum = counters.life.callbacks().saturating_add(3);
        // nothing is traced between those samples and this permission
        let resumed_at = trace.len();
        counters.cut_done.store(true, Ordering::Release);
        until(limit, PAUSE, "audio.plazo_callbacks_fundido", || {
            check_callback(counters)?;
            // A met threshold does not turn an error state into success.
            let (state, life) = (stream.current_status(), &counters.life);
            let is_done = evaluate_end(state, life.callbacks(), minimum, life.is_measured())
                .map_err(|()| failure("audio.flujo_detenido"))?;
            let is_whole = trace.len() >= resumed_at + SAMPLES_AFTER;
            Ok((is_done && is_whole).then_some(()))
        })?;
        Ok(resumed_at)
    }

    fn evaluate_end(
        state: StateOutput,
        callbacks: u64,
        minimum: u64,
        is_measured: bool,
    ) -> Result<bool, ()> {
        if matches!(state, StateOutput::Error | StateOutput::ClosedItem) {
            return Err(());
        }
        Ok(callbacks >= minimum && callbacks >= 4 && is_measured)
    }

    // The ramp starts with the first sample after the cut: nothing old comes before it.
    fn ramp_start(trace: &[f32], resumed_at: usize) -> Result<usize, ()> {
        let start_change = trace
            .iter()
            .position(|m| m.to_bits() != 0.0625_f32.to_bits())
            .ok_or(())?;
        if start_change < SAMPLES_BEFORE || start_change - 1 != resumed_at {
            return Err(());
        }
        Ok(resumed_at)
    }

    /// Where the silence that starts there ends, with the first sample of the next ramp, which
    /// is a zero.
    fn silence_end(trace: &[f32], start: usize) -> Result<usize, ()> {
        let rest = trace.get(start..).ok_or(())?;
        let sounds = rest.iter().position(|sample| *sample > 0.0).ok_or(())?;
        let gap = sounds.checked_sub(1).ok_or(())?;
        let is_silent = rest[..gap].iter().all(|sample| sample.abs() <= EPSILON);
        is_silent.then_some(start + gap).ok_or(())
    }

    fn analyze_trace(trace: &[f32], resumed_at: usize) -> Result<(), ()> {
        let is_sane = trace.iter().all(|m| m.is_finite() && m.abs() <= 0.125);
        let start_output = ramp_start(trace, resumed_at)?;
        let end_output = start_output + SAMPLES_FADE;
        let start_input = silence_end(trace, end_output)?;
        let end_input = start_input + SAMPLES_FADE;
        let end_new = start_input + SAMPLES_NEW;
        // what is not in the trace is empty, and so it is neither a ramp nor a level
        let stretch = |start, end| trace.get(start..end).unwrap_or_default();
        let is_right = is_sane
            && is_ramp(stretch(start_output, end_output), 0.0625, false)
            && is_ramp(stretch(start_input, end_input), 0.03125, true)
            && is_level(stretch(end_input, end_new), 0.03125)
            && is_level(stretch(end_new, trace.len()), 0.0);
        is_right.then_some(()).ok_or(())
    }

    /// Whether the samples are all the same amplitude, and there is one at least.
    fn is_level(samples: &[f32], amplitude: f32) -> bool {
        let is_near = |sample: &f32| (sample - amplitude).abs() <= EPSILON;
        !samples.is_empty() && samples.iter().all(is_near)
    }

    /// Whether the samples are a whole ramp from silence, or to it.
    fn is_ramp(samples: &[f32], amplitude: f64, rises: bool) -> bool {
        let is_near = |(sample, index): (&f32, u8)| {
            let step = if rises { index } else { 95 - index };
            let expected = amplitude * f64::from(step) / 95.0;
            (f64::from(*sample) - expected).abs() <= f64::from(EPSILON)
        };
        samples.len() == SAMPLES_FADE && samples.iter().zip(0..).all(is_near)
    }

    #[cfg(test)]
    mod test_suite {
        use super::{
            Arc, CAPACITY_TRACE, Counters, MeasurementCallback, Ordering, ProcessAudio,
            ProcessorAudio, ReceiverFade, Source, StateOutput, Trace, analyze_trace, evaluate_end,
            thread,
        };
        use infrastructure_audio::create_stream_audio;

        // The receiver of the second cycle, which has reserved everything by then.
        fn receiver_of(
            processor: ProcessorAudio<64>,
            counters: &Arc<Counters>,
            trace: &Arc<Trace>,
        ) -> ReceiverFade {
            ReceiverFade {
                processor,
                counters: Arc::clone(counters),
                trace: Arc::clone(trace),
                thread_control: thread::current().id(),
                cycle: 2,
                measurement: MeasurementCallback::default(),
            }
        }

        #[test]
        fn late_link_preserves_samples_without_starting_measurement()
        -> Result<(), Box<dyn std::error::Error>> {
            let (control, producer, processor) = create_stream_audio::<64>(2)?;
            Source { control, producer }.fill(&[0.0625; 64])?;
            let counters = Arc::new(Counters::default());
            let trace = Arc::new(Trace::new(CAPACITY_TRACE));
            let mut receiver = receiver_of(processor, &counters, &trace);
            let mut output_result = [1.0; 512];
            for _ in 0..8 {
                receiver.execute_processing(&mut output_result);
                assert_eq!(output_result, [0.0; 512]);
            }
            assert_eq!(counters.life.callbacks(), 0);
            assert_eq!(trace.len(), 0);
            counters.enabled.store(true, Ordering::Release);
            receiver.execute_processing(&mut output_result);
            assert_eq!(output_result[..64], [0.0625; 64]);
            // the samples wait for the cut, and so does the measurement
            receiver.execute_processing(&mut output_result);
            assert_eq!(output_result, [0.0; 512]);
            assert_eq!(counters.life.callbacks(), 1);
            counters.cut_done.store(true, Ordering::Release);
            for _ in 0..3 {
                receiver.execute_processing(&mut output_result);
            }
            assert_eq!(counters.life.callbacks(), 4);
            assert!(counters.life.is_measured());
            let failed = &counters.life.measurement.error_measurement;
            assert!(!failed.load(Ordering::Acquire));
            Ok(())
        }

        // The server may ask for blocks as small as the ones that the probe wants.
        #[test]
        fn small_blocks_give_the_whole_trace() {
            for sizes in [[128, 128], [256, 256], [128, 256]] {
                let (control, producer, processor) = create_stream_audio::<64>(128).unwrap();
                let mut source = Source { control, producer };
                source.fill(&[0.0625; 4096]).unwrap();
                let counters = Arc::new(Counters::default());
                let trace = Arc::new(Trace::new(CAPACITY_TRACE));
                let processor = processor.with_fade_cutoff(super::SAMPLES_FADE).unwrap();
                let mut receiver = receiver_of(processor, &counters, &trace);
                counters.enabled.store(true, Ordering::Release);
                let mut blocks = sizes.into_iter().cycle();
                let mut play = |receiver: &mut ReceiverFade| {
                    receiver.execute_processing(&mut vec![1.0; blocks.next().unwrap()]);
                };
                for _ in 0..8 {
                    play(&mut receiver);
                }
                source.control.cut_off().unwrap();
                source.fill(&[0.03125; super::SAMPLES_NEW]).unwrap();
                let resumed_at = trace.len();
                assert!((super::SAMPLES_BEFORE..super::SAMPLES_BEFORE + 256).contains(&resumed_at));
                counters.cut_done.store(true, Ordering::Release);
                while trace.len() < resumed_at + super::SAMPLES_AFTER {
                    play(&mut receiver);
                }
                assert!(!counters.error.load(Ordering::Acquire));
                let samples = trace.samples();
                assert_eq!(analyze_trace(&samples, resumed_at), Ok(()), "{sizes:?}");
                let mut stale = samples;
                stale[resumed_at + 300] = 0.0625;
                assert!(analyze_trace(&stale, resumed_at).is_err());
            }
        }

        #[test]
        fn error_state_blocks_acceptance_even_when_threshold_is_met() {
            assert_eq!(evaluate_end(StateOutput::Error, 8, 4, true), Err(()));
            assert_eq!(evaluate_end(StateOutput::ClosedItem, 8, 4, true), Err(()));
            assert_eq!(evaluate_end(StateOutput::Playing, 8, 4, true), Ok(true));
            assert_eq!(evaluate_end(StateOutput::Playing, 3, 4, true), Ok(false));
        }

        fn trace_correct() -> Vec<f32> {
            let mut trace = vec![0.0625; 1024];
            trace.extend((0_u16..96).map(|i| 0.0625 * f32::from(95 - i) / 95.0));
            trace.extend([0.0; 17]);
            trace.extend((0_u16..96).map(|i| 0.03125 * f32::from(i) / 95.0));
            trace.extend([0.03125; 96]);
            trace.extend([0.0; 1024]);
            trace
        }

        #[test]
        fn allows_both_ramps_with_silence_gap() {
            assert!(analyze_trace(&trace_correct(), 1024).is_ok());
            let mut stale = trace_correct();
            stale.splice(1024..1024, [0.0625; 64]);
            assert!(analyze_trace(&stale, 1024).is_err());
        }

        #[test]
        fn rejects_short_trace_and_cutoff_without_ramp() {
            for sequence_length in [0, 1, 512, 1100] {
                assert!(analyze_trace(&trace_correct()[..sequence_length], 1024).is_err());
            }
            let mut abrupt = vec![0.0625; 1024];
            abrupt.extend([0.0; 2048]);
            assert!(analyze_trace(&abrupt, 1024).is_err());
        }

        #[test]
        fn rejects_direct_input_stale_reappearance_and_nonfinite_values() {
            let mut without_input = trace_correct();
            without_input[1137..1233].fill(0.03125);
            assert!(analyze_trace(&without_input, 1024).is_err());
            for sample in [0.0625, f32::NAN, f32::INFINITY] {
                let mut corrupt = trace_correct();
                corrupt[1500] = sample;
                assert!(analyze_trace(&corrupt, 1024).is_err());
            }
        }
    }
}

#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    linux::execute()
}

#[cfg(not(target_os = "linux"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    Err("audio.prueba_fundido_requiere_linux".into())
}
