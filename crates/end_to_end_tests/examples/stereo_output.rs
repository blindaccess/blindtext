//! checks interleaved stereo mixing and pan change inside the callback.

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
    use infrastructure_audio::{
        ChannelMix, ControlAudio, ErrorProcessorMix, ProcessorMix, ProducerAudio, SummaryMix,
        create_stream_audio,
    };

    // frames: the eight seconds of the gates and two of margin to close, at 48 kHz
    const CAPACITY_TRACE: usize = 480_000;
    // the full ring fills before connecting, without refilling in rt.
    const SAMPLES_SOURCE: usize = 4096 * 256;

    #[global_allocator]
    static ALLOCATOR: AllocatorCounter = AllocatorCounter;

    struct Shared {
        enabled: AtomicBool,
        request_change: AtomicBool,
        applied: AtomicBool,
        index_change: AtomicUsize,
        speech_copied: AtomicU64,
        sounds_copied: AtomicU64,
        callbacks: AtomicU64,
        samples: AtomicU64,
        error: AtomicBool,
        destroyed: AtomicU64,
        destructor_other_thread: AtomicBool,
        measuring: ResultMeasurement,
        trace: Vec<AtomicU32>,
        cursor: AtomicUsize,
    }

    impl Shared {
        fn new_item() -> Self {
            Self {
                enabled: AtomicBool::new(false),
                request_change: AtomicBool::new(false),
                applied: AtomicBool::new(false),
                index_change: AtomicUsize::new(usize::MAX),
                speech_copied: AtomicU64::new(0),
                sounds_copied: AtomicU64::new(0),
                callbacks: AtomicU64::new(0),
                samples: AtomicU64::new(0),
                error: AtomicBool::new(false),
                destroyed: AtomicU64::new(0),
                destructor_other_thread: AtomicBool::new(false),
                measuring: ResultMeasurement::default(),
                trace: (0..CAPACITY_TRACE * 2).map(|_| AtomicU32::new(0)).collect(),
                cursor: AtomicUsize::new(0),
            }
        }
    }

    struct ReceiverMix {
        processor: ProcessorMix<256>,
        channel_speech_inverted: ChannelMix,
        channel_sounds_inverted: ChannelMix,
        shared_value: Arc<Shared>,
        thread_control: ThreadId,
        cycle: u8,
        measurement: MeasurementCallback,
    }

    impl ProcessAudio for ReceiverMix {
        fn channels(&self) -> u8 {
            2
        }

        fn execute_processing(&mut self, output_result: &mut [f32]) {
            let mut _guard_measurement = self.measurement.guard_unwind();
            if !self.shared_value.enabled.load(Ordering::Acquire) {
                output_result.fill(0.0);
                return;
            }
            _guard_measurement = self
                .measurement
                .before_of_process(&self.shared_value.measuring, self.cycle == 1);
            let cursor = self.shared_value.cursor.load(Ordering::Relaxed);
            if self.shared_value.request_change.load(Ordering::Acquire)
                && !self.shared_value.applied.load(Ordering::Relaxed)
            {
                if self
                    .processor
                    .establish_channels(self.channel_speech_inverted, self.channel_sounds_inverted)
                    .is_err()
                {
                    self.shared_value.error.store(true, Ordering::Relaxed);
                    output_result.fill(0.0);
                    return;
                }
                self.shared_value
                    .index_change
                    .store(cursor, Ordering::Relaxed);
                self.shared_value.applied.store(true, Ordering::Release);
            }

            let summary = if let Ok(summary) = self.processor.execute_processing(output_result) {
                summary
            } else {
                self.shared_value.error.store(true, Ordering::Relaxed);
                output_result.fill(0.0);
                SummaryMix::default()
            };
            self.shared_value
                .speech_copied
                .fetch_add(summary.voice.copied_items as u64, Ordering::Relaxed);
            self.shared_value
                .sounds_copied
                .fetch_add(summary.sounds.copied_items as u64, Ordering::Relaxed);
            if !output_result.len().is_multiple_of(2) {
                self.shared_value.error.store(true, Ordering::Relaxed);
                output_result.fill(0.0);
                return;
            }
            let end_point = cursor.saturating_add(output_result.len() / 2);
            if end_point > CAPACITY_TRACE {
                self.shared_value.error.store(true, Ordering::Relaxed);
            } else {
                for (destination, demonstration) in self.shared_value.trace
                    [cursor * 2..end_point * 2]
                    .iter()
                    .zip(output_result.iter())
                {
                    if !demonstration.is_finite() || demonstration.abs() > 1.0 {
                        self.shared_value.error.store(true, Ordering::Relaxed);
                    }
                    destination.store(demonstration.to_bits(), Ordering::Relaxed);
                }
                self.shared_value.cursor.store(end_point, Ordering::Release);
            }
            self.shared_value
                .samples
                .fetch_add(output_result.len() as u64, Ordering::Relaxed);
            self.shared_value.callbacks.fetch_add(1, Ordering::Release);
        }
    }

    impl Drop for ReceiverMix {
        fn drop(&mut self) {
            self.shared_value.destructor_other_thread.store(
                thread::current().id() != self.thread_control,
                Ordering::Release,
            );
            self.shared_value.destroyed.fetch_add(1, Ordering::Release);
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

    fn check_cycle(library: LibraryPipewire, cycle: u8) -> Result<(), Box<dyn Error>> {
        let shared_value = Arc::new(Shared::new_item());
        let (control_speech, mut producer_speech, processor_speech) =
            create_stream_audio::<256>(4096)?;
        let (control_sounds, mut producer_sounds, processor_sounds) =
            create_stream_audio::<256>(4096)?;
        prepare_source(&control_speech, &mut producer_speech, 0.0625)?;
        prepare_source(&control_sounds, &mut producer_sounds, 0.125)?;
        let channel_speech = ChannelMix::new_item(1.0, -1.0).map_err(ErrorProcessorMix::from)?;
        let channel_sounds = ChannelMix::new_item(1.0, 1.0).map_err(ErrorProcessorMix::from)?;
        let channel_speech_inverted =
            ChannelMix::new_item(1.0, 1.0).map_err(ErrorProcessorMix::from)?;
        let channel_sounds_inverted =
            ChannelMix::new_item(1.0, -1.0).map_err(ErrorProcessorMix::from)?;
        let processor = ProcessorMix::new_stereo(
            processor_speech,
            processor_sounds,
            4096,
            channel_speech,
            channel_sounds,
        )?;
        let receiver = ReceiverMix {
            processor,
            channel_speech_inverted,
            channel_sounds_inverted,
            shared_value: Arc::clone(&shared_value),
            thread_control: thread::current().id(),
            cycle,
            measurement: MeasurementCallback::default(),
        };
        let gates = prepare_gates(cycle)?;
        let configuration = ConfigurationOutput::stereo(48_000, 128 * u32::from(cycle), 4096)?;
        let mut audio_stream = StreamOutput::new_item(&library, configuration, receiver)?;
        println!("salida preparada pid {} ciclo {cycle}", std::process::id());
        std::io::stdout().flush()?;
        wait_phases_and_end(&audio_stream, &gates, &shared_value)?;
        let callbacks = shared_value.callbacks.load(Ordering::Acquire);
        if callbacks == 0
            || matches!(
                audio_stream.current_status(),
                StateOutput::Error | StateOutput::ClosedItem
            )
        {
            return Err(std::io::Error::other("audio.flujo_mezcla_detendido").into());
        }
        let processed_items = audio_stream.processed_items();
        audio_stream.shut()?;
        audio_stream.shut()?;
        let callbacks_closed = shared_value.callbacks.load(Ordering::Acquire);
        thread::sleep(Duration::from_millis(20));
        if shared_value.callbacks.load(Ordering::Acquire) != callbacks_closed {
            return Err(std::io::Error::other("audio.callback_mezcla_despues_del_cierre").into());
        }
        if processed_items == 0 {
            return Err(
                std::io::Error::other("audio.contadores_frame_mezcla_inconsistentes").into(),
            );
        }
        drop(audio_stream);
        drop(producer_speech);
        drop(producer_sounds);
        validate_shutdown(&shared_value)?;
        let item_index = shared_value.index_change.load(Ordering::Acquire);
        let quantity = shared_value.cursor.load(Ordering::Acquire);
        let trace: Vec<f32> = shared_value.trace[..quantity * 2]
            .iter()
            .map(|demonstration| f32::from_bits(demonstration.load(Ordering::Acquire)))
            .collect();
        analyze_trace(&trace, item_index)
            .map_err(|()| std::io::Error::other("audio.traza_mezcla_invalida"))?;
        let post = quantity
            .checked_sub(item_index)
            .ok_or_else(|| std::io::Error::other("audio.indice_cambio_invalido"))?;
        let voice = shared_value.speech_copied.load(Ordering::Acquire);
        let sounds = shared_value.sounds_copied.load(Ordering::Acquire);
        if item_index < 512 || post < 512 || voice != quantity as u64 || sounds != quantity as u64 {
            return Err(std::io::Error::other("audio.consumo_estereo_invalido").into());
        }
        let reservations = shared_value
            .measuring
            .reservations_rust
            .load(Ordering::Acquire);
        if (cycle == 1 && reservations == 0) || (cycle == 2 && reservations != 0) {
            return Err(std::io::Error::other("audio.reservas_rust_inesperadas").into());
        }
        println!(
            "estereo nativo comprobado ciclo {cycle} fase_a {item_index} fase_b {post} voz_consumida {voice} sonidos_consumidos {sounds}"
        );
        println!("reservas ciclo {cycle} rust {reservations} callbacks_completos 2");
        println!(
            "salida cerrada ciclo {cycle} callbacks {callbacks_closed} procesadas {processed_items} muestras {}",
            shared_value.samples.load(Ordering::Acquire)
        );
        std::io::stdout().flush()?;
        Ok(())
    }

    fn prepare_source<const N: usize>(
        control: &ControlAudio,
        producer: &mut ProducerAudio<N>,
        amplitude: f32,
    ) -> Result<(), Box<dyn Error>> {
        let mark = control
            .current_item()
            .ok_or_else(|| std::io::Error::other("audio.marca_inicial_ausente"))?;
        producer.prepare_generation(&mark)?;
        let samples = vec![amplitude; SAMPLES_SOURCE];
        if producer.author(&samples)? != SAMPLES_SOURCE {
            return Err(std::io::Error::other("audio.muestras_mezcla_incompletas").into());
        }
        Ok(())
    }

    struct Gates {
        hyperlink: PathBuf,
        phase_to: PathBuf,
        phase_b: PathBuf,
    }

    fn wait_phases_and_end(
        audio_stream: &StreamOutput<ReceiverMix>,
        gates: &Gates,
        shared_value: &Shared,
    ) -> Result<(), Box<dyn Error>> {
        let upper_bound = Instant::now() + Duration::from_secs(8);
        loop {
            if shared_value.error.load(Ordering::Acquire) {
                return Err(std::io::Error::other("audio.error_callback_estereo").into());
            }
            if matches!(
                audio_stream.current_status(),
                StateOutput::Error | StateOutput::ClosedItem
            ) {
                return Err(std::io::Error::other("audio.flujo_estereo_detenido").into());
            }
            if gates.hyperlink.is_file() {
                shared_value.enabled.store(true, Ordering::Release);
            }
            let cursor = shared_value.cursor.load(Ordering::Acquire);
            if gates.phase_to.is_file() && cursor >= 512 {
                shared_value.request_change.store(true, Ordering::Release);
            }
            let applied = shared_value.applied.load(Ordering::Acquire);
            let item_index = shared_value.index_change.load(Ordering::Acquire);
            if gates.phase_b.is_file()
                && applied
                && cursor.saturating_sub(item_index) >= 512
                && shared_value.callbacks.load(Ordering::Acquire) >= 4
                && shared_value
                    .measuring
                    .measurement_finished
                    .load(Ordering::Acquire)
            {
                return Ok(());
            }
            if Instant::now() >= upper_bound {
                return Err(std::io::Error::other("audio.plazo_estereo_pipewire").into());
            }
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn validate_shutdown(shared_value: &Shared) -> Result<(), Box<dyn Error>> {
        if shared_value.error.load(Ordering::Acquire)
            || shared_value.destroyed.load(Ordering::Acquire) != 1
            || shared_value.destructor_other_thread.load(Ordering::Acquire)
            || shared_value
                .measuring
                .error_measurement
                .load(Ordering::Acquire)
            || !shared_value
                .measuring
                .measurement_finished
                .load(Ordering::Acquire)
        {
            return Err(std::io::Error::other("audio.cierre_o_medicion_mezcla_invalido").into());
        }
        Ok(())
    }

    fn prepare_gates(cycle: u8) -> Result<Gates, Box<dyn Error>> {
        let runtime = PathBuf::from(std::env::var("XDG_RUNTIME_DIR")?);
        let private = runtime
            .parent()
            .and_then(Path::file_name)
            .and_then(|object_name| object_name.to_str())
            .is_some_and(|object_name| object_name.starts_with("blindtext-sesion-audio."));
        if !runtime.is_absolute()
            || !runtime.is_dir()
            || runtime
                .file_name()
                .is_none_or(|object_name| object_name != "runtime")
            || !private
        {
            return Err(std::io::Error::other("audio.runtime_no_privado").into());
        }
        let gates = Gates {
            hyperlink: runtime.join(format!("salida-enlazada-{cycle}")),
            phase_to: runtime.join(format!("estereo-fase-a-{cycle}")),
            phase_b: runtime.join(format!("estereo-fase-b-{cycle}")),
        };
        if [&gates.hyperlink, &gates.phase_to, &gates.phase_b]
            .iter()
            .any(|gate| gate.exists())
        {
            return Err(std::io::Error::other("audio.gate_preexistente").into());
        }
        Ok(gates)
    }

    fn analyze_trace(trace: &[f32], item_index: usize) -> Result<(), ()> {
        if !trace.len().is_multiple_of(2)
            || item_index < 512
            || item_index > trace.len() / 2
            || trace.len() / 2 - item_index < 512
        {
            return Err(());
        }
        for (frame_state, couple) in trace.as_chunks::<2>().0.iter().enumerate() {
            let anticipated = if frame_state < item_index {
                [0.0625, 0.125]
            } else {
                [0.125, 0.0625]
            };
            if couple[0].to_bits() != f32::to_bits(anticipated[0])
                || couple[1].to_bits() != f32::to_bits(anticipated[1])
            {
                return Err(());
            }
        }
        Ok(())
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
