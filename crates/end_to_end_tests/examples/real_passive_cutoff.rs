//! Optional passive cut, only with an own uinput and real voice/audio controls. Explicit control
//! codes, without XKB. It does not measure latency, kernel, or audible audio.
#![forbid(unsafe_code)]
#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
#[global_allocator]
static ALLOCATOR: ffi_linux::AllocatorCounter = ffi_linux::AllocatorCounter;

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
#[path = "support/cancelled_voice.rs"]
mod cancelled_voice;

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
mod linux {
    use application_layer::{AudioOutput, CutSpeech, SpeechEngine};
    use domain::PolicyCutoffKeyboard::{AnyKeystroke, OnlyControl};
    use domain::{PolicyCutoffKeyboard, Priority};
    use ffi_espeak::PreparationEspeak;
    use ffi_linux::{
        ConfigurationKeyboardVirtual, DeviceInput, Errno, ErrorReadingInput, EventInputRaw,
        InterestSocket, KeyboardVirtual, ResultEmptyingVirtual, StateKeyVirtual,
        count_reservations, wait_socket,
    };
    use infrastructure_audio::{ControlAudio, ProcessorAudio, ProducerAudio, create_stream_audio};
    use infrastructure_input::{
        CauseEndPassive, ConfigurationCutoffPassive, ReaderPassiveCutoff, ReportCutoffPassive,
        StateAttentionPassive,
    };
    use infrastructure_speech::{ConfigurationEspeak, ControlSpeech, Espeak};
    use std::{
        error::Error,
        io,
        os::fd::{AsFd, AsRawFd},
        path::{Path, PathBuf},
        time::{Duration, Instant, SystemTime, UNIX_EPOCH},
    };
    type Outcome<T> = Result<T, Box<dyn Error>>;

    struct Trial {
        engine: Espeak,
        voice: ControlSpeech,
        audio: ControlAudio,
        producer: ProducerAudio<4>,
        processor: ProcessorAudio<4>,
    }
    impl Trial {
        fn new_item() -> Outcome<Self> {
            let preparation = PreparationEspeak::new_instance()?;
            let engine = Espeak::make(preparation, ConfigurationEspeak::default())?;
            let voice = engine.control();
            let (audio, producer, processor) = create_stream_audio::<4>(2)?;
            // Warm up both controls before measuring the handling.
            require(
                CutSpeech::with_controls(&voice, &audio).is_ok(),
                "pasivo.warmup",
            )?;
            let (_, reservations) = count_reservations(|| std::hint::black_box(vec![0_u8; 4096]));
            require(reservations > 0, "pasivo.contador_inactivo")?;
            Ok(Self {
                engine,
                voice,
                audio,
                producer,
                processor,
            })
        }
        fn prepare_announcement(&mut self) -> Outcome<()> {
            let mark = self
                .audio
                .current_item()
                .ok_or_else(|| failure("pasivo.sin_marca"))?;
            self.producer.prepare_generation(&mark)?;
            self.producer.author(&[0.5, 0.25])?;
            self.engine
                .launch("anuncio anterior al corte pasivo", Priority::Enqueue)?;
            Ok(())
        }
        fn effect(&mut self) -> Outcome<()> {
            let mut output_result = [9.0; 4];
            require(
                self.processor
                    .execute_processing(&mut output_result)
                    .dropped_items
                    == 2
                    && output_result
                        .iter()
                        .all(|demonstration| demonstration.to_bits() == 0),
                "pasivo.audio_no_cortado",
            )?;
            crate::cancelled_voice::check_cancelled(&mut self.engine)
        }
        fn policy(
            &mut self,
            item_index: u32,
            source_object: &mut KeyboardVirtual,
            policy: PolicyCutoffKeyboard,
            expected_values: usize,
        ) -> Outcome<()> {
            require(
                ReaderPassiveCutoff::open_resource(ConfigurationCutoffPassive::default())?
                    .is_none(),
                "pasivo.default_no_apagado",
            )?;
            let mut observer = DeviceInput::open_resource(item_index)?;
            observer.set_clock_monotonic()?;
            require(
                !observer.synchronize_state_keys()?.there_is_pressed(),
                "pasivo.origen_no_neutro",
            )?;
            let config = ConfigurationCutoffPassive::activated(item_index, policy, &[29, 97])?;
            let mut reader = ReaderPassiveCutoff::open_resource(config)?
                .ok_or_else(|| failure("pasivo.sin_lector"))?;
            let descriptor = reader
                .descriptor()
                .ok_or_else(|| failure("pasivo.sin_fd"))?
                .as_raw_fd();
            self.prepare_announcement()?;
            // Both openings already exist. F24 and Control do not introduce characters.
            emit_sequence(source_object)?;
            let cuts = self.handle_batch(&mut reader, expected_values)?;
            let (report, reservations) =
                count_reservations(|| reader.manage(&self.voice, &self.audio));
            require(
                reservations == 0
                    && report.current_status() == StateAttentionPassive::WithoutData
                    && report.events_read() == 0
                    && report.cuts() == 0,
                "pasivo.restos_lector",
            )?;
            self.effect()?;
            check_sequence(&mut observer)?;
            reader.shut();
            reader.shut();
            require(reader.descriptor().is_none(), "pasivo.cierre")?;
            check_closed(descriptor)?;
            println!("pasivo {policy:?}: 12 eventos intactos, {cuts} cortes y cero reservas Rust");
            Ok(())
        }
        fn handle_batch(
            &self,
            reader: &mut ReaderPassiveCutoff,
            expected_values: usize,
        ) -> Outcome<usize> {
            let upper_bound = Instant::now() + Duration::from_secs(3);
            let (mut read_values, mut processed_values, mut cuts) = (0, 0, 0);
            while read_values < 12 {
                require(Instant::now() < upper_bound, "pasivo.plazo_atencion")?;
                let (report, reservations) =
                    count_reservations(|| reader.manage(&self.voice, &self.audio));
                validate_report(&report, reservations)?;
                read_values += report.events_read();
                processed_values += report.events_processed();
                cuts += report.cuts();
                wait_attention(report.current_status(), reader, upper_bound)?;
            }
            require(
                read_values == 12 && processed_values == 12 && cuts == expected_values,
                "pasivo.conteos",
            )?;
            Ok(cuts)
        }
        fn withdrawal_event(
            &self,
            item_index: u32,
            source_object: KeyboardVirtual,
            file_path: &Path,
        ) -> Outcome<()> {
            let config = ConfigurationCutoffPassive::activated(
                item_index,
                PolicyCutoffKeyboard::AnyKeystroke,
                &[29, 97],
            )?;
            let mut reader = ReaderPassiveCutoff::open_resource(config)?
                .ok_or_else(|| failure("pasivo.sin_lector_retiro"))?;
            let descriptor = reader
                .descriptor()
                .ok_or_else(|| failure("pasivo.sin_fd_retiro"))?
                .as_raw_fd();
            source_object.release_resource()?;
            wait_removal(file_path)?;
            let (report, reservations) =
                count_reservations(|| reader.manage(&self.voice, &self.audio));
            require(
                reservations == 0
                    && matches!(
                        report.current_status(),
                        StateAttentionPassive::Completed(CauseEndPassive::Reading(
                            ErrorReadingInput::Platform(Errno::NODEV)
                        ))
                    ),
                "pasivo.retiro_no_nodev",
            )?;
            require(reader.descriptor().is_none(), "pasivo.retiro_no_cerro")?;
            check_closed(descriptor)?;
            reader.shut();
            reader.shut();
            Ok(())
        }
    }

    pub(super) fn execute() -> Outcome<()> {
        // Exclusively for the VM without an active compositor, verified by the caller.
        let object_name = format!(
            "blindtext-pasivo-{}-{}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
        );
        let codes: Vec<u16> = (1..=31).chain([97, 194]).collect();
        let config = ConfigurationKeyboardVirtual::new_instance(&object_name, &codes)?;
        let mut source_object = KeyboardVirtual::make(&config)?;
        let file_path = PathBuf::from("/sys/devices/virtual/input").join(source_object.sysname());
        let item_index = wait_node(&file_path)?;
        require(
            std::fs::read_to_string(file_path.join("name"))?.trim_end() == object_name,
            "pasivo.nombre_no_propio",
        )?;
        let mut trial = Trial::new_item()?;
        trial.policy(item_index, &mut source_object, AnyKeystroke, 4)?;
        trial.policy(item_index, &mut source_object, OnlyControl, 2)?;
        trial.withdrawal_event(item_index, source_object, &file_path)?;
        println!(
            "default apagado, lector pasivo y observador concurrentes, cierre idempotente y retiro comprobados"
        );
        println!(
            "control explícito sin XKB; no mide latencia, reservas del kernel ni corte audible"
        );
        Ok(())
    }

    fn validate_report<V, A>(
        report: &ReportCutoffPassive<V, A>,
        reservations: usize,
    ) -> Outcome<()> {
        require(
            reservations == 0 && report.results().all(Result::is_ok),
            "pasivo.reserva_o_corte",
        )?;
        require(
            report.results().count() == report.cuts(),
            "pasivo.resultados_no_coinciden",
        )
    }

    fn wait_attention(
        current_status: StateAttentionPassive,
        reader: &ReaderPassiveCutoff,
        upper_bound: Instant,
    ) -> Outcome<()> {
        match current_status {
            StateAttentionPassive::Dataset | StateAttentionPassive::Halted => Ok(()),
            StateAttentionPassive::WithoutData => {
                wait_socket(
                    reader
                        .descriptor()
                        .ok_or_else(|| failure("pasivo.cerrado_antes"))?,
                    InterestSocket::Reading,
                    upper_bound,
                )?;
                Ok(())
            }
            StateAttentionPassive::Completed(_) => Err(failure("pasivo.fin_inesperado").into()),
        }
    }

    fn check_sequence(observer: &mut DeviceInput) -> Outcome<()> {
        let upper_bound = Instant::now() + Duration::from_secs(3);
        let mut events = [EventInputRaw::default(); 12];
        let mut read_values = 0;
        while read_values < events.len() {
            require(Instant::now() < upper_bound, "pasivo.plazo_observador")?;
            match observer.read_from(&mut events[read_values..]) {
                Ok(0) => return Err(failure("pasivo.observador_vacio").into()),
                Ok(quantity) => read_values += quantity,
                Err(ErrorReadingInput::Platform(Errno::AGAIN | Errno::INTR)) => {
                    wait_socket(&*observer, InterestSocket::Reading, upper_bound)?;
                }
                Err(error) => return Err(error.into()),
            }
        }
        for (item_index, input_event) in events.iter().enumerate() {
            let anticipated = if item_index % 2 == 1 {
                (0, 0, 0)
            } else {
                (
                    1,
                    if item_index < 6 { 194 } else { 29 },
                    [1, 2, 0][(item_index / 2) % 3],
                )
            };
            require(
                (
                    input_event.value_type,
                    input_event.source_code,
                    input_event.input_value,
                ) == anticipated,
                "pasivo.evento_modificado",
            )?;
        }
        require(
            observer.read_from(&mut events) == Err(ErrorReadingInput::Platform(Errno::AGAIN)),
            "pasivo.observador_sobrantes",
        )
    }

    fn emit_sequence(source_object: &mut KeyboardVirtual) -> Outcome<()> {
        for source_code in [194, 29] {
            for current_status in [
                StateKeyVirtual::PressedKey,
                StateKeyVirtual::Repeated,
                StateKeyVirtual::ReleasedResource,
            ] {
                transmit_message(source_object, source_code, current_status)?;
            }
        }
        Ok(())
    }

    fn transmit_message(
        source_object: &mut KeyboardVirtual,
        source_code: u16,
        current_status: StateKeyVirtual,
    ) -> Outcome<()> {
        source_object.enqueue_key(source_code, current_status)?;
        let upper_bound = Instant::now() + Duration::from_secs(3);
        while Instant::now() < upper_bound {
            if source_object.empty_pending()? == ResultEmptyingVirtual::CompleteItem {
                return Ok(());
            }
            wait_socket(source_object.as_fd(), InterestSocket::Writing, upper_bound)?;
        }
        Err(failure("pasivo.salida_vencida").into())
    }
    fn wait_node(file_path: &Path) -> Outcome<u32> {
        let upper_bound = Instant::now() + Duration::from_secs(3);
        while Instant::now() < upper_bound {
            if file_path.try_exists()? {
                for input_entry in std::fs::read_dir(file_path)? {
                    let object_name = input_entry?.file_name();
                    if let Some(item_index) = object_name
                        .to_str()
                        .and_then(|object_name| object_name.strip_prefix("event"))
                        .and_then(|item_index| item_index.parse::<u32>().ok())
                        && Path::new(&format!("/dev/input/event{item_index}")).exists()
                    {
                        return Ok(item_index);
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        Err(failure("pasivo.nodo_no_publicado").into())
    }
    fn wait_removal(file_path: &Path) -> Outcome<()> {
        let upper_bound = Instant::now() + Duration::from_secs(3);
        while Instant::now() < upper_bound {
            if !file_path.try_exists()? {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        Err(failure("pasivo.dispositivo_no_retirado").into())
    }
    fn check_closed(descriptor: i32) -> Outcome<()> {
        match std::fs::symlink_metadata(format!("/proc/self/fd/{descriptor}")) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.into()),
            Ok(_) => Err(failure("pasivo.fd_abierto").into()),
        }
    }
    fn require(condition: bool, source_code: &'static str) -> Outcome<()> {
        if condition {
            Ok(())
        } else {
            Err(failure(source_code).into())
        }
    }
    fn failure(source_code: &'static str) -> io::Error {
        io::Error::other(source_code)
    }
}
#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    linux::execute()
}
#[cfg(not(all(target_os = "linux", target_pointer_width = "64")))]
fn main() {}
