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
#[path = "support/virtual_keyboards.rs"]
mod virtual_keyboards;

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
mod linux {
    use crate::virtual_keyboards::{
        Outcome, Published, Raw, SYNC, check_counter, check_descriptor_closed, check_drained,
        failure, open_monotonic, raw, receive, require, unique_name, wait_removal,
    };
    use application_layer::{AudioOutput, CutSpeech, SpeechEngine};
    use domain::PolicyCutoffKeyboard::{AnyKeystroke, OnlyControl};
    use domain::{PolicyCutoffKeyboard, Priority};
    use ffi_espeak::PreparationEspeak;
    use ffi_linux::StateKeyVirtual::{PressedKey, ReleasedResource, Repeated};
    use ffi_linux::{
        DeviceInput, Errno, ErrorReadingInput, InterestSocket, count_reservations, wait_socket,
    };
    use infrastructure_audio::{ControlAudio, ProcessorAudio, ProducerAudio, create_stream_audio};
    use infrastructure_input::{
        CauseEndPassive, ConfigurationCutoffPassive, ReaderPassiveCutoff, ReportCutoffPassive,
        StateAttentionPassive,
    };
    use infrastructure_speech::{ConfigurationEspeak, ControlSpeech, Espeak};
    use std::os::fd::AsRawFd;
    use std::time::{Duration, Instant};

    // F24 and Control do not introduce characters.
    const CODES_SENT: [u16; 2] = [194, 29];
    const CODES_CONTROL: [u16; 2] = [29, 97];

    struct Trial {
        engine: Espeak,
        voice: ControlSpeech,
        audio: ControlAudio,
        producer: ProducerAudio<4>,
        processor: ProcessorAudio<4>,
    }
    impl Trial {
        fn new() -> Outcome<Self> {
            let preparation = PreparationEspeak::new()?;
            let engine = Espeak::make(preparation, ConfigurationEspeak::default())?;
            let voice = engine.control();
            let (audio, producer, processor) = create_stream_audio::<4>(2)?;
            // Warm up both controls before measuring the handling.
            require(
                CutSpeech::with_controls(&voice, &audio).is_ok(),
                "pasivo.warmup",
            )?;
            check_counter();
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
                .current()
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
        /// With the policy, each key cuts so many times, and another reader still sees every event.
        fn policy(
            &mut self,
            own: &mut Published,
            policy: PolicyCutoffKeyboard,
            cuts_expected: [usize; 2],
        ) -> Outcome<()> {
            let mut observer = open_idle(own.index)?;
            let (mut reader, descriptor) = open_reader(own.index, policy)?;
            self.prepare_announcement()?;
            // Both openings already exist.
            let cuts = self.cuts_of_keys(own, &mut reader, cuts_expected)?;
            self.check_nothing_left(&mut reader)?;
            self.effect()?;
            check_sequence(&mut observer)?;
            close_reader(reader, descriptor)?;
            println!("pasivo {policy:?}: 12 eventos intactos, {cuts} cortes y cero reservas Rust");
            Ok(())
        }

        /// Sends each state of each key and counts its cuts before the next one is sent.
        fn cuts_of_keys(
            &self,
            own: &mut Published,
            reader: &mut ReaderPassiveCutoff,
            expected: [usize; 2],
        ) -> Outcome<usize> {
            let mut cuts = 0;
            for (code, expected) in CODES_SENT.into_iter().zip(expected) {
                // a press and its repetition cut, and a release never does
                for (state, of_state) in [(PressedKey, 1), (Repeated, 1), (ReleasedResource, 0)] {
                    own.send(code, state)?;
                    cuts += self.handle_state(reader, of_state.min(expected))?;
                }
            }
            Ok(cuts)
        }

        fn check_nothing_left(&self, reader: &mut ReaderPassiveCutoff) -> Outcome<()> {
            let (report, reservations) =
                count_reservations(|| reader.manage(&self.voice, &self.audio));
            require(reservations == 0, "pasivo.reserva_o_corte")?;
            let is_idle = report.current_status() == StateAttentionPassive::WithoutData
                && (report.events_read(), report.cuts()) == (0, 0);
            require(is_idle, "pasivo.restos_lector")
        }

        fn handle_state(
            &self,
            reader: &mut ReaderPassiveCutoff,
            expected_values: usize,
        ) -> Outcome<usize> {
            let upper_bound = Instant::now() + Duration::from_secs(3);
            let (mut read_values, mut processed_values, mut cuts) = (0, 0, 0);
            while read_values < 2 {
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
                read_values == 2 && processed_values == 2 && cuts == expected_values,
                "pasivo.conteos",
            )?;
            Ok(cuts)
        }
        /// The reader closes by itself when its keyboard goes.
        fn withdrawal_event(&self, own: Published) -> Outcome<()> {
            let (mut reader, descriptor) = open_reader(own.index, AnyKeystroke)?;
            own.keyboard.release_resource()?;
            wait_removal(&own.path)?;
            let (report, reservations) =
                count_reservations(|| reader.manage(&self.voice, &self.audio));
            let gone = CauseEndPassive::Reading(ErrorReadingInput::Platform(Errno::NODEV));
            let is_gone = report.current_status() == StateAttentionPassive::Completed(gone);
            require(reservations == 0 && is_gone, "pasivo.retiro_no_nodev")?;
            require(reader.descriptor().is_none(), "pasivo.retiro_no_cerro")?;
            close_reader(reader, descriptor)
        }
    }

    /// Another reader of a keyboard that has no key down.
    fn open_idle(index: u32) -> Outcome<DeviceInput> {
        let observer = open_monotonic(index)?;
        let state = observer.synchronize_state_keys()?;
        require(!state.there_is_pressed(), "pasivo.origen_no_neutro")?;
        Ok(observer)
    }

    /// A reader of the keyboard and its descriptor.
    fn open_reader(
        index: u32,
        policy: PolicyCutoffKeyboard,
    ) -> Outcome<(ReaderPassiveCutoff, i32)> {
        let config = ConfigurationCutoffPassive::activated(index, policy, &CODES_CONTROL)?;
        let reader = ReaderPassiveCutoff::open_resource(config)?
            .ok_or_else(|| failure("pasivo.sin_lector"))?;
        let descriptor = reader
            .descriptor()
            .ok_or_else(|| failure("pasivo.sin_fd"))?
            .as_raw_fd();
        Ok((reader, descriptor))
    }

    /// Closing twice is the same as closing once.
    fn close_reader(mut reader: ReaderPassiveCutoff, descriptor: i32) -> Outcome<()> {
        reader.shut();
        reader.shut();
        require(reader.descriptor().is_none(), "pasivo.cierre")?;
        check_descriptor_closed(descriptor);
        Ok(())
    }

    fn check_off_by_default() -> Outcome<()> {
        let by_default = ReaderPassiveCutoff::open_resource(ConfigurationCutoffPassive::default())?;
        require(by_default.is_none(), "pasivo.default_no_apagado")
    }

    pub(super) fn execute() -> Outcome<()> {
        // Exclusively for the VM without an active compositor, verified by the caller.
        let name = unique_name("blindtext-pasivo")?;
        let codes: Vec<u16> = (1..=31).chain([97, 194]).collect();
        let mut own = Published::new(&name, &codes)?;
        let published = std::fs::read_to_string(own.path.join("name"))?;
        require(published.trim_end() == name, "pasivo.nombre_no_propio")?;
        check_off_by_default()?;
        let mut trial = Trial::new()?;
        trial.policy(&mut own, AnyKeystroke, [2, 2])?;
        trial.policy(&mut own, OnlyControl, [0, 2])?;
        trial.withdrawal_event(own)?;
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

    /// The other reader of the keyboard got every event as it was sent.
    fn check_sequence(observer: &mut DeviceInput) -> Outcome<()> {
        let events = receive::<12>(observer)?;
        let of_key = |code| [1, 2, 0].map(|value| [(1, code, value), SYNC]);
        let expected: [[[Raw; 2]; 3]; 2] = CODES_SENT.map(of_key);
        let is_intact = events.iter().map(raw).eq(expected
            .as_flattened()
            .as_flattened()
            .iter()
            .copied());
        require(is_intact, "pasivo.evento_modificado")?;
        check_drained(observer, "pasivo.observador_sobrantes")
    }
}

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    linux::execute()
}
#[cfg(not(all(target_os = "linux", target_pointer_width = "64")))]
fn main() {}
