//! Manual probe of virtual modifiers over real events in a private session.

#![forbid(unsafe_code)]

#[cfg(target_os = "linux")]
#[path = "keyboard_common/mod.rs"]
mod keyboard_common;

#[cfg(target_os = "linux")]
#[global_allocator]
static ALLOCATOR: ffi_linux::AllocatorCounter = ffi_linux::AllocatorCounter;

#[cfg(target_os = "linux")]
mod linux {
    use application_layer::reader_keys::{
        AssignmentModifier, AssociationShortcut, EventResolved, ProcessorShortcuts,
        ProfileKeyboard, TableShortcuts, prepare_modifiers_reader,
    };
    use domain::{KeyEvent, OperatingMode, ReaderCommand};
    use infrastructure_wayland::{
        ClientInput, ConfigurationMonitor, ConfigurationServiceInput,
        start_service_input_with_shortcuts,
    };
    use std::error::Error;
    use std::time::{Duration, Instant};

    use super::keyboard_common::{self, require, without_reserving};

    type Outcome<T> = Result<T, Box<dyn Error>>;
    type Client = ClientInput<std::convert::Infallible, std::convert::Infallible>;
    struct ControlNull;
    impl application_layer::CutoffImmediate for ControlNull {
        type Error = std::convert::Infallible;
        fn cut_off(&self) -> Result<(), Self::Error> {
            Ok(())
        }
    }

    const ASSIGNMENTS: [AssignmentModifier; 3] = [
        AssignmentModifier {
            symbol: 0xFF63,
            mask: 1,
        },
        AssignmentModifier {
            symbol: 0xFF9E,
            mask: 1,
        },
        AssignmentModifier {
            symbol: 0xFFE5,
            mask: 2,
        },
    ];

    #[derive(Clone, Copy)]
    struct Step {
        symbol: u32,
        // none indicates the pair of a letter; some represents a standalone key of its own.
        released_resource: Option<bool>,
        virtual_devices: u32,
        indicator: &'static str,
        operation_mode: OperatingMode,
        reader_command: Option<ReaderCommand>,
    }

    const ASSOCIATIONS_SHORTCUTS: [AssociationShortcut; 3] = [
        AssociationShortcut {
            operation_mode: OperatingMode::Focus,
            symbol: 97,
            modifiers_virtual: 1,
            state_xkb: 0,
            reader_command: ReaderCommand::GoToTheCharacterNext,
        },
        AssociationShortcut {
            operation_mode: OperatingMode::Navigation,
            symbol: 97,
            modifiers_virtual: 1,
            state_xkb: 0,
            reader_command: ReaderCommand::GoTOTheWordNext,
        },
        AssociationShortcut {
            operation_mode: OperatingMode::Focus,
            symbol: 97,
            modifiers_virtual: 3,
            state_xkb: 0,
            reader_command: ReaderCommand::GoTOTheLineNext,
        },
    ];

    const STEPS: [Step; 13] = [
        Step {
            symbol: 0xFF63,
            released_resource: Some(false),
            virtual_devices: 1,
            indicator: "insert abajo",
            operation_mode: OperatingMode::Focus,
            reader_command: None,
        },
        Step {
            symbol: 0xFF9E,
            released_resource: Some(false),
            virtual_devices: 1,
            indicator: "numerico abajo",
            operation_mode: OperatingMode::Focus,
            reader_command: None,
        },
        Step {
            symbol: 97,
            released_resource: None,
            virtual_devices: 1,
            indicator: "a con ambos",
            operation_mode: OperatingMode::Focus,
            reader_command: Some(ReaderCommand::GoToTheCharacterNext),
        },
        Step {
            symbol: 0xFF63,
            released_resource: Some(true),
            virtual_devices: 1,
            indicator: "insert arriba",
            operation_mode: OperatingMode::Navigation,
            reader_command: None,
        },
        Step {
            symbol: 97,
            released_resource: None,
            virtual_devices: 1,
            indicator: "a con numerico",
            operation_mode: OperatingMode::Navigation,
            reader_command: Some(ReaderCommand::GoTOTheWordNext),
        },
        Step {
            symbol: 0xFF9E,
            released_resource: Some(true),
            virtual_devices: 0,
            indicator: "numerico arriba",
            operation_mode: OperatingMode::Sleeping,
            reader_command: None,
        },
        Step {
            symbol: 97,
            released_resource: None,
            virtual_devices: 0,
            indicator: "a libre",
            operation_mode: OperatingMode::Sleeping,
            reader_command: None,
        },
        Step {
            symbol: 0xFFE5,
            released_resource: Some(false),
            virtual_devices: 2,
            indicator: "caps abajo",
            operation_mode: OperatingMode::Focus,
            reader_command: None,
        },
        Step {
            symbol: 0xFF63,
            released_resource: Some(false),
            virtual_devices: 3,
            indicator: "ambos abajo",
            operation_mode: OperatingMode::Focus,
            reader_command: None,
        },
        Step {
            symbol: 97,
            released_resource: None,
            virtual_devices: 3,
            indicator: "a con caps",
            operation_mode: OperatingMode::Focus,
            reader_command: Some(ReaderCommand::GoTOTheLineNext),
        },
        Step {
            symbol: 0xFFE5,
            released_resource: Some(true),
            virtual_devices: 1,
            indicator: "caps arriba",
            operation_mode: OperatingMode::Focus,
            reader_command: None,
        },
        Step {
            symbol: 0xFF63,
            released_resource: Some(true),
            virtual_devices: 0,
            indicator: "todos arriba",
            operation_mode: OperatingMode::Focus,
            reader_command: None,
        },
        Step {
            symbol: 98,
            released_resource: None,
            virtual_devices: 0,
            indicator: "b libre",
            operation_mode: OperatingMode::Focus,
            reader_command: None,
        },
    ];

    /// The service, the processor of its events and how long they may take.
    struct Probe<'a> {
        client: Client,
        processor: ProcessorShortcuts<'a>,
        wait: ffi_linux::WaitEpoll,
        limit: Instant,
        // The code of each modifier that is down.
        codes: [Option<u16>; ASSIGNMENTS.len()],
        /// The last press of a modifier.
        pressed: Option<KeyEvent>,
    }

    pub(super) fn execute() -> Outcome<()> {
        let runtime = keyboard_common::validate_session_private()?;
        let address = std::env::var("DBUS_SESSION_BUS_ADDRESS")?;
        // The assignments are validated before claiming the name or installing captures.
        let processor = processor_of_test()?;
        let (service, client) = start_service_input_with_shortcuts(
            ConfigurationServiceInput {
                direction_value: &address,
                monitor: ConfigurationMonitor::default(),
                capacity_output: 32,
                policy_cutoff: domain::PolicyCutoffKeyboard::AnyKeystroke,
                limit_opening: Instant::now() + Duration::from_secs(5),
            },
            infrastructure_wayland::shortcuts::Shortcuts::exact(processor.symbols_captured(), &[]),
            ControlNull,
            ControlNull,
        )?;
        let mut probe = Probe::new(client, processor)?;
        probe.run_steps()?;
        let held = probe.held()?;
        keyboard_common::close_service(service, &mut probe.processor, held, &runtime)?;
        Ok(keyboard_common::say("virtuales cerrados")?)
    }

    // The shortcuts and the modifiers that the steps use.
    fn processor_of_test() -> Outcome<ProcessorShortcuts<'static>> {
        let preparation =
            prepare_modifiers_reader(ProfileKeyboard::Desktop, true, &ASSIGNMENTS[2..])?;
        Ok(ProcessorShortcuts::new(
            TableShortcuts::new(&ASSOCIATIONS_SHORTCUTS)?,
            preparation,
            OperatingMode::Focus,
        ))
    }

    impl<'a> Probe<'a> {
        fn new(client: Client, processor: ProcessorShortcuts<'a>) -> Outcome<Self> {
            let wait = ffi_linux::WaitEpoll::new()?;
            wait.add_to_end(client.descriptor_notice(), 1, false)?;
            keyboard_common::control_positive();
            keyboard_common::say("preparado")?;
            Ok(Self {
                client,
                processor,
                wait,
                limit: Instant::now() + Duration::from_secs(20),
                codes: [None; ASSIGNMENTS.len()],
                pressed: None,
            })
        }

        // The modifier that is still down at the end.
        fn held(&self) -> Outcome<KeyEvent> {
            let missing = || keyboard_common::failure("teclado.virtual.sin_modificador");
            Ok(self.pressed.ok_or_else(missing)?)
        }

        fn run_steps(&mut self) -> Outcome<()> {
            for (index, step) in STEPS.into_iter().enumerate() {
                match step.released_resource {
                    None => self.check_letter(step)?,
                    Some(released) => self.check_modifier(step, released)?,
                }
                // The consumer changes the mode in order, without restarting held keys.
                match index {
                    2 => self.processor.change_mode(OperatingMode::Navigation),
                    4 => self.processor.change_mode(OperatingMode::Sleeping),
                    6 => self.processor.change_mode(OperatingMode::Focus),
                    _ => {}
                }
                keyboard_common::say(step.indicator)?;
            }
            Ok(())
        }

        /// The press and the release of a letter have the same code and the same state.
        fn check_letter(&mut self, step: Step) -> Outcome<()> {
            let press = self.wait_event(step, false)?;
            let release = self.wait_event(step, true)?;
            let is_pair = press.source_code == release.source_code
                && press.current_status == release.current_status;
            Ok(require(is_pair, "teclado.virtual.pareja_no_coincide")?)
        }

        /// A modifier is released with the code of its press.
        fn check_modifier(&mut self, step: Step, released: bool) -> Outcome<()> {
            let event = self.wait_event(step, released)?;
            let code = event.source_code;
            if !released {
                self.pressed = Some(event);
            }
            let slot = ASSIGNMENTS
                .iter()
                .zip(&mut self.codes)
                .find(|(assignment, _)| assignment.symbol == step.symbol);
            let Some((_, slot)) = slot else {
                return Ok(());
            };
            if !released {
                *slot = Some(code);
                return Ok(());
            }
            let is_pair = slot.take() == Some(code);
            Ok(require(is_pair, "teclado.virtual.codigo_liberacion")?)
        }

        fn wait_event(&mut self, step: Step, released: bool) -> Outcome<KeyEvent> {
            loop {
                self.client.consume_notice()?;
                if let Some(resolved) = self.next_resolved()? {
                    check_event(&resolved, step, released)?;
                    return Ok(resolved.event.key);
                }
                let left = self
                    .limit
                    .checked_duration_since(Instant::now())
                    .ok_or_else(|| keyboard_common::failure("teclado.virtual.secuencia_vencida"))?;
                self.wait.wait_until_ready(Some(left))?;
            }
        }

        /// The processor is measured apart from the getter, so that the counters are not nested.
        fn next_resolved(&mut self) -> Outcome<Option<EventResolved>> {
            let client = &mut self.client;
            let event =
                without_reserving("teclado.virtual.getter_reservo", || client.next_event())??;
            let Some(event) = event else {
                return Ok(None);
            };
            let processor = &mut self.processor;
            let resolved = without_reserving("teclado.virtual.procesador_reservo", || {
                processor.execute_processing(std::hint::black_box(event.key))
            })??;
            let is_same = resolved.event.key == event.key;
            require(is_same, "teclado.virtual.evento_alterado")?;
            Ok(Some(resolved))
        }
    }

    /// The event is the one of the step, and carries its modifiers, its mode and its command.
    fn check_event(
        resolved: &EventResolved,
        step: Step,
        released: bool,
    ) -> Result<(), std::io::Error> {
        let received = resolved.event.key;
        let is_letter = step.released_resource.is_none();
        let is_key = received.symbol == step.symbol
            && received.released_resource == released
            && received.source_code != 0
            && received.unichar == if is_letter { step.symbol } else { 0 };
        let is_resolved = resolved.event.modifiers_virtual == step.virtual_devices
            && resolved.operation_mode == step.operation_mode
            && resolved.reader_command == step.reader_command.filter(|_| !released);
        if !is_key || !is_resolved {
            eprintln!(
                "paso={}, evento={resolved:?}, esperado={}",
                step.indicator, step.virtual_devices
            );
        }
        require(
            is_key && is_resolved,
            "teclado.virtual.evento_o_estado_incorrecto",
        )
    }
}

#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    linux::execute()
}

#[cfg(not(target_os = "linux"))]
fn main() {}
