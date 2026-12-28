//! Tests the real mono PCM delivery of Daniela High to a private `PipeWire`.
//!
//! After building the example, run it from the repository root.
//!
//! ```sh
//! cargo build --locked --release -p end_to_end_tests --example piper_output_null
//! ORT_DISABLE_TELEMETRY=1 scripts/audio-null.sh -- timeout --foreground -k 3s 90s \
//!   target/release/examples/piper_output_null /ruta/libonnxruntime.so \
//!   voz.onnx.json encoder.onnx decoder.onnx "Sí."
//! ```
//! The text is optional. The probe accepts a sentence of up to 4096 bytes and at most 4096
//! identifiers after phonemization. The private graph runs at 48 kHz.

#[cfg(any(target_os = "linux", test))]
#[path = "piper_output_null/sent_message.rs"]
mod sent_message;

#[cfg(target_os = "linux")]
#[path = "piper_output_null/input_entry.rs"]
mod input_entry;

#[cfg(target_os = "linux")]
mod linux {
    use std::cell::Cell;
    use std::error::Error;
    use std::fs;
    use std::io;
    use std::num::{NonZeroU8, NonZeroUsize};
    use std::os::unix::fs::{FileTypeExt, PermissionsExt};
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::thread;
    use std::time::{Duration, Instant};

    use application_layer::AudioOutput;
    use concurrency::CounterGeneration;
    use ffi_onnxruntime::{RuntimeOnnx, ThreadsSession};
    use ffi_pipewire::{
        ConfigurationOutput, LibraryPipewire, ProcessAudio, StateOutput, StreamOutput,
    };
    use infrastructure_audio::{ProcessorAudio, ProducerAudio, create_stream_audio};
    use infrastructure_speech::piper::{
        AcceptancePcmPiper, AreaEncodingPiper, ConfigurationPiper, DecoderPiper, EncoderPiper,
        ErrorEncodingPiper, PacePiper, StateStreamPiper, StreamSegmentsPiper, ValidityPiper,
        warm_daniela,
    };

    type Outcome<T> = Result<T, Box<dyn Error>>;

    const BLOCK: usize = 64;
    // The ring must hold more than a whole run (128 frames of 256 samples): while the decoder
    // computes the next one, the audio comes out of what is already written.
    const BLOCKS_RING: usize = 1024;
    const MAX_IDS: usize = 4096;
    const PAUSE: Duration = Duration::from_millis(1);
    /// Timeout for connecting and for the first PCM.
    const TIMEOUT_PCM: Duration = Duration::from_secs(15);
    /// No-progress timeout: each block accepted or copied renews it. A long phrase is not cut for
    /// being long, but a real stall still fails.
    const TIMEOUT_WITHOUT_PROGRESS: Duration = Duration::from_secs(5);
    // The longest segment of the reader.
    const MAXIMUM_SEGMENT: NonZeroUsize = NonZeroUsize::MIN.saturating_add(127);

    #[derive(Default)]
    struct Observation {
        copied_items: AtomicUsize,
        signal_marker: AtomicBool,
        invalidates: AtomicBool,
    }

    struct Recipient {
        processor: ProcessorAudio<BLOCK>,
        observation: Arc<Observation>,
    }

    impl ProcessAudio for Recipient {
        fn execute_processing(&mut self, destination: &mut [f32]) {
            let summary = self.processor.execute_processing(destination);
            if summary.disconnected
                || summary.dropped_items > 0
                || destination
                    .iter()
                    .any(|demonstration| !demonstration.is_finite())
            {
                self.observation.invalidates.store(true, Ordering::Release);
            }
            if summary.first_no_null.is_some() {
                self.observation
                    .signal_marker
                    .store(true, Ordering::Relaxed);
            }
            self.observation
                .copied_items
                .fetch_add(summary.copied_items, Ordering::Release);
        }
    }

    struct ProbeAudio {
        audio_stream: StreamOutput<Recipient>,
        producer: ProducerAudio<BLOCK>,
        observation: Arc<Observation>,
        frequency_hz: u32,
    }

    pub(super) fn execute() -> Outcome<()> {
        check_session_private()?;
        let call_arguments = super::input_entry::call_arguments()?;
        let configuration = ConfigurationPiper::desde_json(&fs::read(call_arguments.json)?)?;
        if configuration.frequency_hz() != 22_050 {
            return Err(io::Error::other("piper.sonda_frecuencia_distinta_de_daniela").into());
        }
        let model_encoder = fs::read(call_arguments.serializer)?;
        let model_decoder = fs::read(call_arguments.message_decoder)?;
        let runtime = RuntimeOnnx::load_data(&call_arguments.library)?;
        let phonemes =
            super::input_entry::phonemes(call_arguments.spoken_text.as_deref(), &configuration)?;
        test_models(
            &runtime,
            &configuration,
            &model_encoder,
            &model_decoder,
            &phonemes,
        )
    }

    fn test_models(
        runtime: &RuntimeOnnx,
        configuration: &ConfigurationPiper,
        model_encoder: &[u8],
        model_decoder: &[u8],
        phonemes: &str,
    ) -> Outcome<()> {
        let ids_necessary = configuration.amount_ids(phonemes)?;
        if ids_necessary > MAX_IDS {
            return Err(ErrorEncodingPiper::DestinationInsufficient {
                necessary_items: ids_necessary,
            }
            .into());
        }
        let environment = runtime.create_environment(NonZeroU8::MIN.saturating_add(1))?;
        let serializer = EncoderPiper::prepare(
            &environment,
            model_encoder,
            configuration,
            ThreadsSession::SharedItems,
        )?;
        let message_decoder = DecoderPiper::prepare_daniela(
            &environment,
            model_decoder,
            ThreadsSession::SharedItems,
            13,
        )?;
        let mut ids = vec![0; ids_necessary];
        test_audio(
            &serializer,
            &message_decoder,
            configuration,
            phonemes,
            &mut ids,
        )
    }

    fn test_audio(
        serializer: &EncoderPiper<'_>,
        message_decoder: &DecoderPiper<'_>,
        configuration: &ConfigurationPiper,
        phonemes: &str,
        ids: &mut [i64],
    ) -> Outcome<()> {
        let generations = CounterGeneration::new_item();
        let validity = ValidityPiper::of_order(&generations, generations.current_item());
        let mut area = AreaEncodingPiper::new_instance(ids);
        let mut space = vec![0.0; message_decoder.capacity_area(MAXIMUM_SEGMENT)?];
        let cost = warm_daniela(serializer, message_decoder, &mut area, &mut space)?;
        let frequency_hz = configuration.frequency_hz();
        let duration = domain::DanielaDuration::default();
        let pace = PacePiper::new_item(frequency_hz, duration, MAXIMUM_SEGMENT, cost);
        let latent = serializer.serialize(phonemes, &mut area)?;
        let (mut piper, _cancellation) = StreamSegmentsPiper::new_item(
            message_decoder,
            &latent,
            pace,
            Duration::ZERO,
            validity,
        )?;
        let mut audio = ProbeAudio::new_instance(frequency_hz)?;
        let outcome = audio.check_delivery(&mut piper, &mut space);
        if outcome.is_err() {
            // Invalidates the prefix still in the ring and exits without retrying the run.
            let _ = audio.producer.cut_off();
        }
        let close_out = audio.audio_stream.shut();
        let report = outcome?;
        close_out?;
        println!("{report}");
        Ok(())
    }

    fn check_session_private() -> io::Result<()> {
        let error = || io::Error::other("piper.sonda_requiere_audio_nulo");
        if [
            "PIPEWIRE_RUNTIME_DIR",
            "PIPEWIRE_REMOTE",
            "PIPEWIRE_CORE",
            "PIPEWIRE_PROPS",
        ]
        .iter()
        .any(|keycode| std::env::var_os(keycode).is_some())
        {
            return Err(error());
        }
        let runtime = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").ok_or_else(error)?);
        check_directory_private(&runtime)?;
        check_process_private(&runtime)
    }

    fn check_directory_private(runtime: &Path) -> io::Result<()> {
        let root = runtime
            .parent()
            .and_then(Path::file_name)
            .and_then(|object_name| object_name.to_str());
        if !runtime.is_absolute()
            || !root.is_some_and(|root| root.starts_with("blindtext-sesion-audio."))
            || runtime
                .file_name()
                .is_none_or(|object_name| object_name != "runtime")
            || fs::symlink_metadata(runtime)?.permissions().mode() & 0o777 != 0o700
            || !fs::symlink_metadata(runtime.join("pipewire-0"))?
                .file_type()
                .is_socket()
        {
            return Err(io::Error::other("piper.sonda_requiere_audio_nulo"));
        }
        Ok(())
    }

    fn check_process_private(runtime: &Path) -> io::Result<()> {
        let error = || io::Error::other("piper.sonda_requiere_audio_nulo");
        let pid = std::env::var("BLINDTEXT_PIPEWIRE_PID")
            .ok()
            .and_then(|spoken_text| spoken_text.parse::<u32>().ok())
            .filter(|&pid| pid > 1)
            .ok_or_else(error)?;
        let procedure = PathBuf::from(format!("/proc/{pid}"));
        if fs::read_link(procedure.join("exe"))?
            .file_name()
            .is_none_or(|object_name| object_name != "pipewire")
        {
            return Err(error());
        }
        let environment = fs::read(procedure.join("environ"))?;
        let same_session = environment.split(|&byte| byte == 0).any(|input_entry| {
            input_entry.strip_prefix(b"XDG_RUNTIME_DIR=")
                == Some(runtime.as_os_str().as_encoded_bytes())
        });
        if !same_session {
            return Err(error());
        }
        Ok(())
    }

    fn check_stream(
        audio_stream: &StreamOutput<Recipient>,
        obs: &Observation,
        upper_bound: &Cell<Instant>,
    ) -> Outcome<()> {
        if Instant::now() >= upper_bound.get() {
            return Err(io::Error::other("piper.sonda_plazo_pcm").into());
        }
        if let Some(cause) = audio_stream.cause_failure() {
            return Err(io::Error::other(format!("piper.sonda_fallo_pipewire {cause:?}")).into());
        }
        if audio_stream.current_status() != StateOutput::Playing
            || obs.invalidates.load(Ordering::Acquire)
        {
            return Err(io::Error::other("piper.sonda_pcm_invalido").into());
        }
        Ok(())
    }

    impl ProbeAudio {
        fn new_instance(frequency_hz: u32) -> Outcome<Self> {
            let library = LibraryPipewire::load_data()?;
            let (control, mut producer, processor) = create_stream_audio::<BLOCK>(BLOCKS_RING)?;
            let mark = control
                .current_item()
                .ok_or_else(|| io::Error::other("piper.sonda_marca_ausente"))?;
            producer.prepare_generation(&mark)?;
            let observation = Arc::new(Observation::default());
            let receiver = Recipient {
                processor,
                observation: Arc::clone(&observation),
            };
            let configuration = ConfigurationOutput::new_instance(frequency_hz, 128, 4096)?;
            let audio_stream = StreamOutput::new_item(&library, configuration, receiver)?;
            Ok(Self {
                audio_stream,
                producer,
                observation,
                frequency_hz,
            })
        }

        fn check_delivery(
            &mut self,
            piper: &mut StreamSegmentsPiper<'_>,
            space: &mut [f32],
        ) -> Outcome<String> {
            let hyperlink = Command::new("python3")
                .arg("-B")
                .arg("scripts/link-null-stream.py")
                .arg(std::process::id().to_string())
                .stdin(Stdio::null())
                .status()?;
            if !hyperlink.success() {
                return Err(io::Error::other("piper.sonda_enlace_nulo_fallido").into());
            }
            let upper_bound = Cell::new(Instant::now() + TIMEOUT_PCM);
            while matches!(
                self.audio_stream.current_status(),
                StateOutput::Connecting | StateOutput::Paused
            ) && Instant::now() < upper_bound.get()
            {
                thread::sleep(PAUSE);
            }
            let accepted_items = self.transmit_message(piper, space, &upper_bound)?;
            self.producer.finish_phrase();
            let copied_items = self.wait_consumption(accepted_items, &upper_bound)?;
            let time_elapsed = self.audio_stream.time_elapsed()?;
            super::sent_message::check_clock(time_elapsed.rate_num, time_elapsed.rate_denom)?;
            // The adapter only invokes the processor if the negotiated format matches.
            Ok(format!(
                "piper_salida_nula frecuencia_cliente_validada_hz={} frecuencia_grafo_hz={}/{} \
                 muestras_aceptadas={accepted_items} muestras_copiadas={copied_items} pcm_finito_y_con_senial=si",
                self.frequency_hz, time_elapsed.rate_denom, time_elapsed.rate_num,
            ))
        }

        fn transmit_message(
            &mut self,
            piper: &mut StreamSegmentsPiper<'_>,
            space: &mut [f32],
            upper_bound: &Cell<Instant>,
        ) -> Outcome<usize> {
            let mut accepted_items = 0;
            loop {
                check_stream(&self.audio_stream, &self.observation, upper_bound)?;
                let mut failure = None;
                let current_status = piper.emit_next(space, |pcm, _| {
                    let author = super::sent_message::output_all(&mut self.producer, pcm, || {
                        check_stream(&self.audio_stream, &self.observation, upper_bound)
                    });
                    if let Err(error) = author {
                        failure = Some(error);
                        return AcceptancePcmPiper::Denied;
                    }
                    // There is progress: the no-progress deadline is renewed
                    upper_bound.set(Instant::now() + TIMEOUT_WITHOUT_PROGRESS);
                    accepted_items += pcm.len();
                    let copied_items = self.observation.copied_items.load(Ordering::Acquire);
                    let pending_items = u32::try_from(accepted_items.saturating_sub(copied_items))
                        .unwrap_or(u32::MAX);
                    AcceptancePcmPiper::Queued {
                        audio_pending: Duration::from_secs_f64(
                            f64::from(pending_items) / f64::from(self.frequency_hz),
                        ),
                    }
                })?;
                if let Some(error) = failure {
                    return Err(error);
                }
                match current_status {
                    StateStreamPiper::Emitted(_) => (),
                    StateStreamPiper::Completed => return Ok(accepted_items),
                    other_item => {
                        return Err(io::Error::other(format!(
                            "piper.sonda_flujo_interrumpido {other_item:?}"
                        ))
                        .into());
                    }
                }
            }
        }

        fn wait_consumption(
            &self,
            accepted_items: usize,
            upper_bound: &Cell<Instant>,
        ) -> Outcome<usize> {
            if accepted_items == 0 {
                return Err(io::Error::other("piper.sonda_sin_pcm").into());
            }
            let wait_until_ready =
                || check_stream(&self.audio_stream, &self.observation, upper_bound);
            // only what PipeWire takes gives more time
            let mut before = self.observation.copied_items.load(Ordering::Acquire);
            upper_bound.set(Instant::now() + TIMEOUT_WITHOUT_PROGRESS);
            let copied_items = loop {
                wait_until_ready()?;
                let copied_items = self.observation.copied_items.load(Ordering::Acquire);
                if copied_items >= accepted_items {
                    break copied_items;
                }
                if copied_items > before {
                    before = copied_items;
                    upper_bound.set(Instant::now() + TIMEOUT_WITHOUT_PROGRESS);
                }
                thread::sleep(PAUSE);
            };
            if copied_items != accepted_items
                || !self.observation.signal_marker.load(Ordering::Relaxed)
            {
                return Err(io::Error::other("piper.sonda_copias_o_senial_invalidas").into());
            }
            // Ensures that the last copy is already in a buffer delivered to PipeWire.
            let provided = self.audio_stream.provided();
            upper_bound.set(Instant::now() + TIMEOUT_WITHOUT_PROGRESS);
            while self.audio_stream.provided() == provided {
                wait_until_ready()?;
                thread::sleep(PAUSE);
            }
            wait_until_ready()?;
            Ok(copied_items)
        }
    }
}

#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    linux::execute()
}

#[cfg(not(target_os = "linux"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    Err("piper.sonda_requiere_linux".into())
}
