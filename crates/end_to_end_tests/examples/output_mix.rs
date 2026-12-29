//! Checks native mono mix and independent mute within the callback.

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

    const CAPACITY_TRACE: usize = 65_536;
    // Covers four maximum callbacks of de4096 and shutdown margin without refilling in rt.
    const SAMPLES_SOURCE: usize = 65_536;
    const EPSILON: f32 = 1.0e-7;

    #[global_allocator]
    static ALLOCATOR: AllocatorCounter = AllocatorCounter;

    struct Shared {
        /// The stream is linked. Until then nothing is taken nor traced.
        enabled: AtomicBool,
        request_silence: AtomicBool,
        applied: AtomicBool,
        index_silence: AtomicUsize,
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
        fn new() -> Self {
            Self {
                enabled: AtomicBool::new(false),
                request_silence: AtomicBool::new(false),
                applied: AtomicBool::new(false),
                index_silence: AtomicUsize::new(usize::MAX),
                speech_copied: AtomicU64::new(0),
                sounds_copied: AtomicU64::new(0),
                callbacks: AtomicU64::new(0),
                samples: AtomicU64::new(0),
                error: AtomicBool::new(false),
                destroyed: AtomicU64::new(0),
                destructor_other_thread: AtomicBool::new(false),
                measuring: ResultMeasurement::default(),
                trace: (0..CAPACITY_TRACE).map(|_| AtomicU32::new(0)).collect(),
                cursor: AtomicUsize::new(0),
            }
        }
    }

    struct ReceiverMix {
        processor: ProcessorMix<256>,
        muted_speech_channel: ChannelMix,
        channel_sounds_active: ChannelMix,
        shared_value: Arc<Shared>,
        thread_control: ThreadId,
        cycle: u8,
        measurement: MeasurementCallback,
    }

    impl ReceiverMix {
        // Silence the voice once it has been asked, and tell whether it could be done.
        fn silence_voice(&mut self, cursor: usize) -> bool {
            let shared = &self.shared_value;
            if !shared.request_silence.load(Ordering::Acquire)
                || shared.applied.load(Ordering::Relaxed)
            {
                return true;
            }
            let (voice, sounds) = (self.muted_speech_channel, self.channel_sounds_active);
            if self.processor.establish_channels(voice, sounds).is_err() {
                return false;
            }
            shared.index_silence.store(cursor, Ordering::Relaxed);
            shared.applied.store(true, Ordering::Release);
            true
        }
    }

    impl ProcessAudio for ReceiverMix {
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
            if !self.silence_voice(cursor) {
                self.shared_value.error.store(true, Ordering::Relaxed);
                output_result.fill(0.0);
                return;
            }

            let summary = if let Ok(summary) = self.processor.execute_processing(output_result) {
                summary
            } else {
                self.shared_value.error.store(true, Ordering::Relaxed);
                output_result.fill(0.0);
                SummaryMix::default()
            };
            if self.shared_value.applied.load(Ordering::Acquire) {
                self.shared_value
                    .speech_copied
                    .fetch_add(summary.voice.copied_items as u64, Ordering::Relaxed);
                self.shared_value
                    .sounds_copied
                    .fetch_add(summary.sounds.copied_items as u64, Ordering::Relaxed);
            }
            let end_point = cursor.saturating_add(output_result.len());
            if end_point > self.shared_value.trace.len() {
                self.shared_value.error.store(true, Ordering::Relaxed);
            } else {
                for (destination, demonstration) in self.shared_value.trace[cursor..end_point]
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
        let shared_value = Arc::new(Shared::new());
        let (control_speech, mut producer_speech, processor_speech) =
            create_stream_audio::<256>(256)?;
        let (control_sounds, mut producer_sounds, processor_sounds) =
            create_stream_audio::<256>(256)?;
        prepare_source(&control_speech, &mut producer_speech, 0.0625)?;
        prepare_source(&control_sounds, &mut producer_sounds, 0.125)?;
        let channel_speech = ChannelMix::new(0.5, 0.0).map_err(ErrorProcessorMix::from)?;
        let channel_sounds = ChannelMix::new(1.0, 0.0).map_err(ErrorProcessorMix::from)?;
        let muted_speech_channel = ChannelMix::new(0.0, 0.0).map_err(ErrorProcessorMix::from)?;
        let processor = ProcessorMix::new(
            processor_speech,
            processor_sounds,
            4096,
            channel_speech,
            channel_sounds,
        )?;
        let receiver = ReceiverMix {
            processor,
            muted_speech_channel,
            channel_sounds_active: channel_sounds,
            shared_value: Arc::clone(&shared_value),
            thread_control: thread::current().id(),
            cycle,
            measurement: MeasurementCallback::default(),
        };
        let gate = prepare_gate(cycle)?;
        let configuration = ConfigurationOutput::new(48_000, 128 * u32::from(cycle), 4096)?;
        let mut audio_stream = StreamOutput::new(&library, configuration, receiver)?;
        println!("salida preparada pid {} ciclo {cycle}", std::process::id());
        std::io::stdout().flush()?;
        wait_silence_and_end(&audio_stream, &gate, &shared_value)?;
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
        let item_index = shared_value.index_silence.load(Ordering::Acquire);
        let quantity = shared_value.cursor.load(Ordering::Acquire);
        let trace: Vec<f32> = shared_value.trace[..quantity]
            .iter()
            .map(|demonstration| f32::from_bits(demonstration.load(Ordering::Acquire)))
            .collect();
        analyze_trace(&trace, item_index)
            .map_err(|()| std::io::Error::other("audio.traza_mezcla_invalida"))?;
        save_trace(cycle, &trace)?;
        let post = quantity
            .checked_sub(item_index)
            .ok_or_else(|| std::io::Error::other("audio.indice_silencio_invalido"))?;
        let voice = shared_value.speech_copied.load(Ordering::Acquire);
        let sounds = shared_value.sounds_copied.load(Ordering::Acquire);
        if post == 0 || voice != post as u64 || sounds != post as u64 {
            return Err(std::io::Error::other("audio.consumo_mezcla_post_mute_invalido").into());
        }
        let reservations = shared_value
            .measuring
            .reservations_rust
            .load(Ordering::Acquire);
        if (cycle == 1 && reservations == 0) || (cycle == 2 && reservations != 0) {
            return Err(std::io::Error::other("audio.reservas_rust_inesperadas").into());
        }
        println!(
            "mezcla nativa comprobada ciclo {cycle} mezcladas {item_index} post_mute {post} voz_consumida {voice} sonidos_consumidos {sounds}"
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

    // Stop if the callback or the stream has failed.
    fn check_running(
        audio_stream: &StreamOutput<ReceiverMix>,
        shared_value: &Shared,
    ) -> Result<(), std::io::Error> {
        if shared_value.error.load(Ordering::Acquire) {
            return Err(std::io::Error::other("audio.error_callback_mezcla"));
        }
        match audio_stream.current_status() {
            StateOutput::Error | StateOutput::ClosedItem => {
                Err(std::io::Error::other("audio.flujo_mezcla_detendido"))
            }
            _ => Ok(()),
        }
    }

    fn wait_silence_and_end(
        audio_stream: &StreamOutput<ReceiverMix>,
        gate: &Path,
        shared_value: &Shared,
    ) -> Result<(), Box<dyn Error>> {
        let upper_bound = Instant::now() + Duration::from_secs(8);
        let mut callbacks_observed = None;
        loop {
            check_running(audio_stream, shared_value)?;
            let is_linked = gate.is_file();
            shared_value.enabled.store(is_linked, Ordering::Release);
            let callbacks = shared_value.callbacks.load(Ordering::Acquire);
            if callbacks_observed.is_none()
                && is_linked
                && shared_value.cursor.load(Ordering::Acquire) >= 512
            {
                callbacks_observed = Some(callbacks);
                shared_value.request_silence.store(true, Ordering::Release);
            }
            let mute = shared_value.applied.load(Ordering::Acquire);
            let cursor = shared_value.cursor.load(Ordering::Acquire);
            let post_copied = shared_value.speech_copied.load(Ordering::Acquire);
            let post_sounds = shared_value.sounds_copied.load(Ordering::Acquire);
            let measurement = shared_value
                .measuring
                .measurement_finished
                .load(Ordering::Acquire);
            if mute
                && callbacks >= callbacks_observed.unwrap_or(u64::MAX).saturating_add(2)
                && cursor.saturating_sub(shared_value.index_silence.load(Ordering::Acquire))
                    >= 2 * 128
                && callbacks >= 4
                && measurement
                && post_copied >= 2 * 128
                && post_sounds >= 2 * 128
            {
                return Ok(());
            }
            if Instant::now() >= upper_bound {
                return Err(std::io::Error::other("audio.plazo_mezcla_pipewire").into());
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

    fn prepare_gate(cycle: u8) -> Result<PathBuf, Box<dyn Error>> {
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
        let gate = runtime.join(format!("salida-enlazada-{cycle}"));
        if gate.exists() {
            return Err(std::io::Error::other("audio.gate_preexistente").into());
        }
        Ok(gate)
    }

    fn save_trace(cycle: u8, samples: &[f32]) -> Result<(), Box<dyn Error>> {
        if let Some(name_prefix) = std::env::var_os("BLINDTEXT_TRAZA_MEZCLA") {
            let file_path =
                PathBuf::from(format!("{}-{cycle}.hex", Path::new(&name_prefix).display()));
            if !file_path.is_absolute() {
                return Err(std::io::Error::other("audio.ruta_traza_no_absoluta").into());
            }
            let file_item = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(file_path)?;
            let mut output_result = std::io::BufWriter::new(file_item);
            for demonstration in samples {
                writeln!(output_result, "{:08x}", demonstration.to_bits())?;
            }
            output_result.flush()?;
        }
        Ok(())
    }

    fn analyze_trace(trace: &[f32], index_silence: usize) -> Result<(), ()> {
        if index_silence < 512
            || index_silence > trace.len()
            || trace[..index_silence]
                .iter()
                .any(|m| !m.is_finite() || (*m - 0.15625).abs() > EPSILON)
            || trace[index_silence..].is_empty()
            || trace[index_silence..]
                .iter()
                .any(|m| !m.is_finite() || (*m - 0.125).abs() > EPSILON)
        {
            return Err(());
        }
        Ok(())
    }

    #[cfg(test)]
    mod test_suite {
        use super::analyze_trace;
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
