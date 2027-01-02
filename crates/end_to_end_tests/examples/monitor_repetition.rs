//! Characterizes real repetitions: the driver holds keys, the probe does not synthesize them.
//! Without `BLINDTEXT_REPETICION_LOCAL=1` it only tells whether the compositor repeats by itself:
//! GNOME 48 and `KWin` 6.3 do not, so there the probe fails.
#![forbid(unsafe_code)]
#[cfg(target_os = "linux")]
#[path = "keyboard_common/mod.rs"]
mod keyboard_common;
#[cfg(target_os = "linux")]
#[global_allocator]
static ALLOCATOR: ffi_linux::AllocatorCounter = ffi_linux::AllocatorCounter;

#[cfg(target_os = "linux")]
mod linux {
    use super::keyboard_common::{self, require, say, without_reserving};
    use application_layer::reader_keys::{
        AssociationShortcut, EventResolved, ProcessorShortcuts, ProfileKeyboard, TableShortcuts,
        prepare_modifiers_reader,
    };
    use domain::{KeyEvent, OperatingMode, PolicyCutoffKeyboard, ReaderCommand};
    use infrastructure_wayland::repetition::ConfigurationRepetition;
    use infrastructure_wayland::{
        ClientInput, ConfigurationMonitor, ConfigurationServiceInput, ThreadInput,
        start_service_input_with_repetition, start_service_input_with_shortcuts,
    };
    use std::convert::Infallible;
    use std::error::Error;
    use std::time::{Duration, Instant};

    type Outcome<T> = Result<T, Box<dyn Error>>;
    type Client = ClientInput<Infallible, Infallible>;
    type InputPair = (ThreadInput<ControlNull, ControlNull>, Client);
    struct ControlNull;
    impl application_layer::CutoffImmediate for ControlNull {
        type Error = Infallible;
        fn cut_off(&self) -> Result<(), Self::Error> {
            Ok(())
        }
    }

    /// The service, the processor of its events and how long they may take.
    struct Probe<'a> {
        client: Client,
        processor: ProcessorShortcuts<'a>,
        wait: ffi_linux::WaitEpoll,
        limit: Instant,
    }

    /// A letter kept down: its virtual modifiers, its command and the stages of its test.
    struct Held {
        symbol: u32,
        modifiers: u32,
        command: Option<ReaderCommand>,
        stages: [&'static str; 3],
        must_repeat: bool,
    }

    pub(super) fn execute() -> Outcome<()> {
        let runtime = keyboard_common::validate_session_private()?;
        let address = std::env::var("DBUS_SESSION_BUS_ADDRESS")?;
        let associations = [AssociationShortcut {
            operation_mode: OperatingMode::Focus,
            symbol: 97,
            modifiers_virtual: 1,
            state_xkb: 0,
            reader_command: ReaderCommand::GoToTheCharacterNext,
        }];
        let processor = ProcessorShortcuts::new(
            TableShortcuts::new(&associations)?,
            prepare_modifiers_reader(ProfileKeyboard::Desktop, false, &[])?,
            OperatingMode::Focus,
        );
        let local = std::env::var("BLINDTEXT_REPETICION_LOCAL").is_ok_and(|value| value == "1");
        let (service, client) = open_service(&address, processor.symbols_captured(), local)?;
        let mut probe = Probe::new(client, processor)?;
        let insert = probe.check_repetitions(local)?;
        keyboard_common::close_service(service, &mut probe.processor, insert, &runtime)?;
        Ok(say("repeticion cerrada")?)
    }

    fn open_service(direction_value: &str, symbols: &[u32], local: bool) -> Outcome<InputPair> {
        let configuration = ConfigurationServiceInput {
            direction_value,
            monitor: ConfigurationMonitor::default(),
            capacity_output: 128,
            policy_cutoff: PolicyCutoffKeyboard::AnyKeystroke,
            limit_opening: Instant::now() + Duration::from_secs(5),
        };
        let service = if local {
            start_service_input_with_repetition(
                configuration,
                infrastructure_wayland::shortcuts::Shortcuts::exact(symbols, &[]),
                ConfigurationRepetition {
                    wait_delay: Duration::from_millis(500),
                    interval: Duration::from_millis(40),
                    keycaps: &[97],
                    alone: &[],
                },
                ControlNull,
                ControlNull,
            )?
        } else {
            start_service_input_with_shortcuts(
                configuration,
                infrastructure_wayland::shortcuts::Shortcuts::exact(symbols, &[]),
                ControlNull,
                ControlNull,
            )?
        };
        Ok(service)
    }

    impl<'a> Probe<'a> {
        fn new(client: Client, processor: ProcessorShortcuts<'a>) -> Outcome<Self> {
            let wait = ffi_linux::WaitEpoll::new()?;
            wait.add_to_end(client.descriptor_notice(), 1, false)?;
            keyboard_common::control_positive();
            say("preparado")?;
            Ok(Self {
                client,
                processor,
                wait,
                limit: Instant::now() + Duration::from_secs(20),
            })
        }

        /// The letter repeats with the reader key held and, unless the reader repeats, without it.
        /// Gives the press of the reader key.
        fn check_repetitions(&mut self, local: bool) -> Outcome<KeyEvent> {
            let insert = self.following()?;
            validate_value(&insert, 0xff63, false, 1, None)?;
            say("insert abajo")?;
            self.sustained(&Held {
                symbol: 97,
                modifiers: 1,
                command: Some(ReaderCommand::GoToTheCharacterNext),
                stages: ["a inicial", "repeticion capturada", "a arriba"],
                must_repeat: true,
            })?;
            let release = self.following()?;
            validate_value(&release, 0xff63, true, 0, None)?;
            let is_pair = original(&release) == released(original(&insert));
            require(is_pair, "teclado.repeticion.insert_no_coincide")?;
            say("insert arriba")?;
            self.sustained(&Held {
                symbol: 98,
                modifiers: 0,
                command: None,
                stages: ["b inicial", "repeticion libre", "b libre"],
                must_repeat: !local,
            })?;
            Ok(original(&insert))
        }

        /// From the press of a letter to its release, with at least three repetitions if it must.
        fn sustained(&mut self, held: &Held) -> Outcome<()> {
            let press = self.following()?;
            validate_value(&press, held.symbol, false, held.modifiers, held.command)?;
            say(held.stages[0])?;
            if !held.must_repeat {
                say("b libre preparada")?;
            }
            let repetitions = self.count_repetitions(held, original(&press))?;
            let is_enough = !held.must_repeat || repetitions >= 3;
            require(is_enough, "teclado.repeticion.insuficientes")?;
            Ok(say(held.stages[2])?)
        }

        /// How many times the letter repeats until its release; the third time is told.
        fn count_repetitions(&mut self, held: &Held, press: KeyEvent) -> Outcome<u32> {
            let mut repetitions = 0_u32;
            while self.repeats(held, press)? {
                repetitions = repetitions.saturating_add(1);
                if held.must_repeat && repetitions == 3 {
                    say(held.stages[1])?;
                }
            }
            Ok(repetitions)
        }

        /// The next event of a held letter: true for one more repetition, false for its release.
        fn repeats(&mut self, held: &Held, press: KeyEvent) -> Outcome<bool> {
            let event = self.following()?;
            let is_release = original(&event).released_resource;
            let command = held.command.filter(|_| !is_release);
            validate_value(&event, held.symbol, is_release, held.modifiers, command)?;
            let expected = if is_release { released(press) } else { press };
            let is_same = original(&event) == expected;
            require(is_same, "teclado.repeticion.pareja_no_coincide")?;
            Ok(!is_release)
        }

        fn following(&mut self) -> Outcome<EventResolved> {
            loop {
                let left = self
                    .limit
                    .checked_duration_since(Instant::now())
                    .ok_or_else(|| {
                        keyboard_common::failure("teclado.repeticion.secuencia_vencida")
                    })?;
                self.client.consume_notice()?;
                if let Some(event) = self.next_resolved()? {
                    return Ok(event);
                }
                self.wait.wait_until_ready(Some(left))?;
            }
        }

        /// The next event, once checked its cut and resolved, without reserving in either step.
        fn next_resolved(&mut self) -> Outcome<Option<EventResolved>> {
            let client = &mut self.client;
            let event = without_reserving("teclado.repeticion.getter_reservo", || {
                std::hint::black_box(client.next_event())
            })??;
            let Some(event) = event else {
                return Ok(None);
            };
            let received = event.key;
            let was_cut = event.result_cutoff.transpose()?.is_some();
            let is_expected = was_cut != received.released_resource && received.source_code != 0;
            require(is_expected, "teclado.repeticion.corte_o_codigo")?;
            let processor = &mut self.processor;
            let resolved = without_reserving("teclado.repeticion.procesador_reservo", || {
                processor.execute_processing(std::hint::black_box(received))
            })??;
            let is_same = original(&resolved) == received;
            require(is_same, "teclado.repeticion.evento_alterado")?;
            Ok(Some(resolved))
        }
    }

    const fn original(event: &EventResolved) -> KeyEvent {
        event.event.key
    }

    const fn released(press: KeyEvent) -> KeyEvent {
        KeyEvent {
            released_resource: true,
            ..press
        }
    }

    fn validate_value(
        delivered_value: &EventResolved,
        symbol: u32,
        released_resource: bool,
        virtual_devices: u32,
        reader_command: Option<ReaderCommand>,
    ) -> Outcome<()> {
        let original = delivered_value.event.key;
        let unichar = if symbol == 0xff63 { 0 } else { symbol };
        if original.symbol != symbol
            || original.released_resource != released_resource
            || original.unichar != unichar
            || original.current_status != 0
            || delivered_value.event.modifiers_virtual != virtual_devices
            || delivered_value.operation_mode != OperatingMode::Focus
            || delivered_value.reader_command != reader_command
        {
            eprintln!("evento incorrecto: {delivered_value:?}");
            return Err(keyboard_common::failure("teclado.repeticion.evento_incorrecto").into());
        }
        Ok(())
    }
}

#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    linux::execute()
}
#[cfg(not(target_os = "linux"))]
fn main() {}
