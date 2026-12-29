//! Checks the native cut fade across the full callback trace.

#[cfg(target_os = "linux")]
#[path = "support/callback_measurement.rs"]
mod callback_measurement;

#[cfg(target_os = "linux")]
mod linux {
    use std::error::Error;
    use std::io::Write;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
    use std::thread::{self, ThreadId};
    use std::time::{Duration, Instant};

    use super::callback_measurement::{MeasurementCallback, ResultMeasurement};
    use application_layer::AudioOutput;
    use ffi_linux::AllocatorCounter;
    use ffi_pipewire::{
        ConfigurationOutput, LibraryPipewire, ProcessAudio, StateOutput, StreamOutput,
    };
    use infrastructure_audio::{ControlAudio, ProcessorAudio, ProducerAudio, create_stream_audio};

    const CAPACITY_TRACE: usize = 65_536;
    const SAMPLES_FADE: usize = 96;
    const EPSILON: f32 = 1.0e-7;

    #[global_allocator]
    static ALLOCATOR: AllocatorCounter = AllocatorCounter;

    #[derive(Default)]
    struct Counters {
        enabled: AtomicBool,
        /// The voice has been cut, so what waited goes on.
        cut_done: AtomicBool,
        callbacks: AtomicU64,
        samples: AtomicU64,
        unacceptable: AtomicBool,
        destroyed: AtomicU64,
        destructor_other_thread: AtomicBool,
        measurement: ResultMeasurement,
    }

    struct Trace {
        samples: Vec<AtomicU32>,
        quantity: AtomicUsize,
        error: AtomicBool,
    }

    impl Trace {
        fn new() -> Self {
            Self {
                samples: (0..CAPACITY_TRACE).map(|_| AtomicU32::new(0)).collect(),
                quantity: AtomicUsize::new(0),
                error: AtomicBool::new(false),
            }
        }
    }

    struct ReceiverFade {
        processor: ProcessorAudio<64>,
        counters: Arc<Counters>,
        trace: Arc<Trace>,
        cursor_trace: usize,
        thread_control: ThreadId,
        cycle: u8,
        measurement: MeasurementCallback,
    }

    impl ProcessAudio for ReceiverFade {
        fn execute_processing(&mut self, output_result: &mut [f32]) {
            let mut _guard_measurement = self.measurement.guard_unwind();
            // The link may take a while: keep samples and measure only active callbacks. After the
            // first one, the samples also wait for the cut, however late the control thread asks it.
            let waits_for_cut =
                self.cursor_trace >= 512 && !self.counters.cut_done.load(Ordering::Acquire);
            if waits_for_cut || !self.counters.enabled.load(Ordering::Acquire) {
                output_result.fill(0.0);
                return;
            }
            _guard_measurement = self
                .measurement
                .before_of_process(&self.counters.measurement, self.cycle == 1);
            ffi_pipewire::ProcessAudio::execute_processing(&mut self.processor, output_result);
            if output_result.len() < 512 {
                self.trace.error.store(true, Ordering::Relaxed);
            }
            for demonstration in output_result.iter().copied() {
                if !demonstration.is_finite() || demonstration.abs() > 0.125 {
                    self.counters.unacceptable.store(true, Ordering::Relaxed);
                }
            }
            self.counters
                .samples
                .fetch_add(output_result.len() as u64, Ordering::Relaxed);
            let end_point = self.cursor_trace.saturating_add(output_result.len());
            if end_point > self.trace.samples.len() {
                self.trace.error.store(true, Ordering::Relaxed);
            } else {
                for (destination, demonstration) in self.trace.samples[self.cursor_trace..end_point]
                    .iter()
                    .zip(output_result.iter())
                {
                    destination.store(demonstration.to_bits(), Ordering::Relaxed);
                }
                self.cursor_trace = end_point;
                self.trace.quantity.store(end_point, Ordering::Release);
            }
            self.counters.callbacks.fetch_add(1, Ordering::Release);
        }
    }

    impl Drop for ReceiverFade {
        fn drop(&mut self) {
            self.counters.destructor_other_thread.store(
                thread::current().id() != self.thread_control,
                Ordering::Release,
            );
            self.counters.destroyed.fetch_add(1, Ordering::Release);
        }
    }

    pub fn execute() -> Result<(), Box<dyn Error>> {
        let library = LibraryPipewire::load_data()?;
        for cycle in 1..=2 {
            check_cycle(library, cycle)?;
        }
        println!(
            "salida nula comprobada ciclos 2; reservas rust medidas, sin latencia ni malloc c"
        );
        Ok(())
    }

    #[allow(clippy::too_many_lines)]
    fn check_cycle(library: LibraryPipewire, cycle: u8) -> Result<(), Box<dyn Error>> {
        let counters = Arc::new(Counters::default());
        let trace = Arc::new(Trace::new());
        let (control, mut producer, processor) = create_stream_audio::<64>(128)?;
        let mark = control
            .current_item()
            .ok_or_else(|| std::io::Error::other("audio.marca_inicial_ausente"))?;
        producer.prepare_generation(&mark)?;
        if producer.author(&[0.0625; 4096])? != 4096 {
            return Err(std::io::Error::other("audio.muestras_viejas_incompletas").into());
        }
        let processor = processor.with_fade_cutoff(SAMPLES_FADE)?;
        let receiver = ReceiverFade {
            processor,
            counters: Arc::clone(&counters),
            trace: Arc::clone(&trace),
            cursor_trace: 0,
            thread_control: thread::current().id(),
            cycle,
            measurement: MeasurementCallback::default(),
        };
        let gate = prepare_gate(cycle)?;
        let configuration = ConfigurationOutput::new(48_000, 128 * u32::from(cycle), 4096)?;
        let mut audio_stream = StreamOutput::new(&library, configuration, receiver)?;
        println!("salida preparada pid {} ciclo {cycle}", std::process::id());
        std::io::stdout().flush()?;
        let resumed_at = wait_and_cut(
            &audio_stream,
            &gate,
            &counters,
            &trace,
            &control,
            &mut producer,
        )?;
        let processed_items = audio_stream.processed_items();
        if processed_items == 0 {
            return Err(std::io::Error::other("audio.sin_callbacks_procesados").into());
        }
        if !evaluate_end(
            audio_stream.current_status(),
            counters.callbacks.load(Ordering::Acquire),
            0,
            counters
                .measurement
                .measurement_finished
                .load(Ordering::Acquire),
        )
        .map_err(|()| std::io::Error::other("audio.flujo_detendido"))?
        {
            return Err(std::io::Error::other("audio.cierre_sin_medicion").into());
        }
        audio_stream.shut()?;
        audio_stream.shut()?;
        let callbacks_closed = counters.callbacks.load(Ordering::Acquire);
        thread::sleep(Duration::from_millis(20));
        if counters.callbacks.load(Ordering::Acquire) != callbacks_closed {
            return Err(std::io::Error::other("audio.callback_despues_del_cierre").into());
        }
        drop(audio_stream);
        drop(producer);
        if counters.destroyed.load(Ordering::Acquire) != 1
            || counters.destructor_other_thread.load(Ordering::Acquire)
        {
            return Err(std::io::Error::other("audio.cierre_fuera_del_control").into());
        }
        if counters
            .measurement
            .error_measurement
            .load(Ordering::Acquire)
        {
            return Err(std::io::Error::other("audio.error_medicion_reservas").into());
        }
        if !counters
            .measurement
            .measurement_finished
            .load(Ordering::Acquire)
        {
            return Err(std::io::Error::other("audio.medicion_incompleta").into());
        }
        if trace.error.load(Ordering::Acquire) || counters.unacceptable.load(Ordering::Acquire) {
            return Err(std::io::Error::other("audio.traza_invalida").into());
        }
        let quantity = trace.quantity.load(Ordering::Acquire);
        let samples: Vec<_> = trace.samples[..quantity]
            .iter()
            .map(|input_value| f32::from_bits(input_value.load(Ordering::Acquire)))
            .collect();
        save_trace(cycle, &samples)?;
        analyze_trace(&samples, resumed_at)
            .map_err(|()| std::io::Error::other("audio.fundido_nativo_invalido"))?;
        let reservations = counters
            .measurement
            .reservations_rust
            .load(Ordering::Acquire);
        if (cycle == 1 && reservations == 0) || (cycle == 2 && reservations != 0) {
            return Err(std::io::Error::other("audio.reservas_rust_inesperadas").into());
        }
        println!("fundido nativo comprobado ciclo {cycle} salida 96 entrada 96 nuevas 192");
        println!("reservas ciclo {cycle} rust {reservations} callbacks_completos 2");
        println!(
            "salida cerrada ciclo {cycle} callbacks {callbacks_closed} procesadas {processed_items} muestras {}",
            counters.samples.load(Ordering::Acquire)
        );
        std::io::stdout().flush()?;
        Ok(())
    }

    fn wait_and_cut(
        audio_stream: &StreamOutput<ReceiverFade>,
        gate: &Path,
        counters: &Counters,
        trace: &Trace,
        control: &ControlAudio,
        producer: &mut ProducerAudio<64>,
    ) -> Result<usize, Box<dyn Error>> {
        let upper_bound = Instant::now() + Duration::from_secs(8);
        loop {
            if trace.error.load(Ordering::Acquire) {
                return Err(std::io::Error::other("audio.capacidad_o_buffer_callback").into());
            }
            if gate.is_file() {
                counters.enabled.store(true, Ordering::Release);
            }
            if gate.is_file() && counters.callbacks.load(Ordering::Acquire) >= 1 {
                let mark = control.cut_off()?;
                producer.prepare_generation(&mark)?;
                if producer.author(&[0.03125; 192])? != 192 {
                    return Err(std::io::Error::other("audio.muestras_nuevas_incompletas").into());
                }
                let callbacks_to_the_cut = counters.callbacks.load(Ordering::Acquire);
                // nothing is traced between the first callback and this permission
                let resumed_at = trace.quantity.load(Ordering::Acquire);
                counters.cut_done.store(true, Ordering::Release);
                wait_trace_final(
                    audio_stream,
                    counters,
                    trace,
                    callbacks_to_the_cut,
                    upper_bound,
                )?;
                return Ok(resumed_at);
            }
            if Instant::now() >= upper_bound {
                return Err(std::io::Error::other("audio.plazo_enlace_pipewire").into());
            }
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn wait_trace_final(
        audio_stream: &StreamOutput<ReceiverFade>,
        counters: &Counters,
        trace: &Trace,
        callbacks_to_the_cut: u64,
        upper_bound: Instant,
    ) -> Result<(), Box<dyn Error>> {
        loop {
            if trace.error.load(Ordering::Acquire) {
                return Err(std::io::Error::other("audio.capacidad_o_buffer_callback").into());
            }
            let callbacks = counters.callbacks.load(Ordering::Acquire);
            let finished_session = counters
                .measurement
                .measurement_finished
                .load(Ordering::Acquire);
            // A met threshold does not turn an error state into success.
            if evaluate_end(
                audio_stream.current_status(),
                callbacks,
                callbacks_to_the_cut.saturating_add(3),
                finished_session,
            )
            .map_err(|()| std::io::Error::other("audio.flujo_detendido"))?
            {
                return Ok(());
            }
            if Instant::now() >= upper_bound {
                return Err(std::io::Error::other("audio.plazo_callbacks_fundido").into());
            }
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn evaluate_end(
        current_status: StateOutput,
        callbacks: u64,
        minimums: u64,
        measurement: bool,
    ) -> Result<bool, ()> {
        if matches!(current_status, StateOutput::Error | StateOutput::ClosedItem) {
            return Err(());
        }
        Ok(callbacks >= minimums && callbacks >= 4 && measurement)
    }

    fn prepare_gate(cycle: u8) -> Result<PathBuf, Box<dyn Error>> {
        let runtime = PathBuf::from(std::env::var("XDG_RUNTIME_DIR")?);
        let parent_private = runtime
            .parent()
            .and_then(Path::file_name)
            .and_then(|object_name| object_name.to_str())
            .is_some_and(|object_name| object_name.starts_with("blindtext-sesion-audio."));
        if !runtime.is_absolute()
            || !runtime.is_dir()
            || runtime
                .file_name()
                .is_none_or(|object_name| object_name != "runtime")
            || !parent_private
        {
            return Err(std::io::Error::other("audio.runtime_no_privado").into());
        }
        let gate = runtime.join(format!("salida-enlazada-{cycle}"));
        if gate.exists() {
            return Err(std::io::Error::other("audio.gate_preexistente").into());
        }
        Ok(gate)
    }

    fn save_trace(cycle: u8, samples: &[f32]) -> Result<(), Box<dyn Error>> {
        if let Some(name_prefix) = std::env::var_os("BLINDTEXT_TRAZA_FUNDIDO") {
            let file_path =
                PathBuf::from(format!("{}-{cycle}.hex", Path::new(&name_prefix).display()));
            if !file_path.is_absolute() {
                return Err(std::io::Error::other("audio.ruta_traza_no_absoluta").into());
            }
            let file_item = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(file_path)?;
            let mut file_item = std::io::BufWriter::new(file_item);
            for demonstration in samples {
                writeln!(file_item, "{:08x}", demonstration.to_bits())?;
            }
            file_item.flush()?;
        }
        Ok(())
    }

    // The ramp starts with the first sample after the cut: nothing old comes before it.
    fn ramp_start(trace: &[f32], resumed_at: usize) -> Result<usize, ()> {
        let start_change = trace
            .iter()
            .position(|m| m.to_bits() != 0.0625_f32.to_bits())
            .ok_or(())?;
        if start_change < 512 || start_change - 1 != resumed_at {
            return Err(());
        }
        Ok(resumed_at)
    }

    fn analyze_trace(trace: &[f32], resumed_at: usize) -> Result<(), ()> {
        if trace.iter().any(|m| !m.is_finite() || m.abs() > 0.125) {
            return Err(());
        }
        let start_output = ramp_start(trace, resumed_at)?;
        let output_result = trace
            .get(start_output..start_output + SAMPLES_FADE)
            .ok_or(())?;
        check_ramp(output_result, 0.0625, false)?;
        let end_output = start_output + SAMPLES_FADE;
        let first_positive = trace
            .get(end_output..)
            .ok_or(())?
            .iter()
            .position(|m| *m > 0.0)
            .ok_or(())?
            + end_output;
        let start_input = first_positive.checked_sub(1).ok_or(())?;
        if start_input < end_output
            || trace[end_output..start_input]
                .iter()
                .any(|m| m.abs() > EPSILON)
        {
            return Err(());
        }
        let input_entry = trace
            .get(start_input..start_input + SAMPLES_FADE)
            .ok_or(())?;
        check_ramp(input_entry, 0.03125, true)?;
        let end_new = start_input + 192;
        let direct_routes = trace.get(start_input + SAMPLES_FADE..end_new).ok_or(())?;
        if direct_routes.iter().any(|m| (*m - 0.03125).abs() > EPSILON)
            || end_new >= trace.len()
            || trace[end_new..].iter().any(|m| m.abs() > EPSILON)
        {
            return Err(());
        }
        Ok(())
    }

    fn check_ramp(samples: &[f32], amplitude: f64, input_entry: bool) -> Result<(), ()> {
        for (item_index, demonstration) in samples.iter().enumerate() {
            let item_index = f64::from(u32::try_from(item_index).map_err(|_| ())?);
            let numerator = if input_entry {
                item_index
            } else {
                95.0 - item_index
            };
            let anticipated = amplitude * numerator / 95.0;
            if (f64::from(*demonstration) - anticipated).abs() > f64::from(EPSILON) {
                return Err(());
            }
        }
        Ok(())
    }
    #[cfg(test)]
    mod test_suite {
        use super::{
            Arc, AudioOutput, Counters, MeasurementCallback, Ordering, ProcessAudio,
            ProcessorAudio, ReceiverFade, StateOutput, Trace, analyze_trace, create_stream_audio,
            evaluate_end, thread,
        };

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
                cursor_trace: 0,
                thread_control: thread::current().id(),
                cycle: 2,
                measurement: MeasurementCallback::default(),
            }
        }

        #[test]
        fn late_link_preserves_samples_without_starting_measurement()
        -> Result<(), Box<dyn std::error::Error>> {
            let (control, mut producer, processor) = create_stream_audio::<64>(2)?;
            let mark = control.current_item().ok_or("marca ausente")?;
            producer.prepare_generation(&mark)?;
            assert_eq!(producer.author(&[0.0625; 64])?, 64);
            let counters = Arc::new(Counters::default());
            let trace = Arc::new(Trace::new());
            let mut receiver = receiver_of(processor, &counters, &trace);
            let mut output_result = [1.0; 512];
            for _ in 0..8 {
                receiver.execute_processing(&mut output_result);
                assert_eq!(output_result, [0.0; 512]);
            }
            assert_eq!(counters.callbacks.load(Ordering::Acquire), 0);
            assert_eq!(trace.quantity.load(Ordering::Acquire), 0);
            counters.enabled.store(true, Ordering::Release);
            receiver.execute_processing(&mut output_result);
            assert_eq!(output_result[..64], [0.0625; 64]);
            // the samples wait for the cut, and so does the measurement
            receiver.execute_processing(&mut output_result);
            assert_eq!(output_result, [0.0; 512]);
            assert_eq!(counters.callbacks.load(Ordering::Acquire), 1);
            counters.cut_done.store(true, Ordering::Release);
            for _ in 0..3 {
                receiver.execute_processing(&mut output_result);
            }
            assert_eq!(counters.callbacks.load(Ordering::Acquire), 4);
            assert!(
                counters
                    .measurement
                    .measurement_finished
                    .load(Ordering::Acquire)
            );
            assert!(
                !counters
                    .measurement
                    .error_measurement
                    .load(Ordering::Acquire)
            );
            Ok(())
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
            for input_value in [0.0625, f32::NAN, f32::INFINITY] {
                let mut corrupt = trace_correct();
                corrupt[1500] = input_value;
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
