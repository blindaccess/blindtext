//! Manual probe of virtual modifiers over real events in a private session.

#![forbid(unsafe_code)]

#[cfg(target_os = "linux")]
#[path = "keyboard_common/mod.rs"]
#[allow(dead_code)] // comparte auxiliares con las demás sondas manuales.
mod keyboard_common;

#[cfg(target_os = "linux")]
#[global_allocator]
static ALLOCATOR: ffi_linux::AllocatorCounter = ffi_linux::AllocatorCounter;

#[cfg(target_os = "linux")]
mod linux {
    use domain::{OperatingMode, ReaderCommand};
    use infrastructure_wayland::keyboard::EventKeyboard;
    use infrastructure_wayland::modifiers::{
        AssignmentModifier, ProfileKeyboard, prepare_modifiers_reader,
    };
    use infrastructure_wayland::shortcut_processor::ProcessorShortcuts;
    use infrastructure_wayland::shortcut_table::{AssociationShortcut, TableShortcuts};
    use infrastructure_wayland::{
        ClientInput, ConfigurationMonitor, ConfigurationServiceInput, ReasonEndInput,
        start_service_input_with_shortcuts_exact,
    };
    use std::error::Error;
    use std::io::Write;
    use std::time::{Duration, Instant};

    use super::keyboard_common;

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

    #[allow(clippy::too_many_lines)]
    pub(super) fn execute() -> Outcome<()> {
        let runtime = keyboard_common::validate_session_private()?;
        let direction_value = std::env::var("DBUS_SESSION_BUS_ADDRESS")?;
        // The assignments are validated before claiming the name or installing captures.
        let preparation =
            prepare_modifiers_reader(ProfileKeyboard::Desktop, true, &ASSIGNMENTS[2..])?;
        let mut processor = ProcessorShortcuts::new_item(
            TableShortcuts::new_instance(&ASSOCIATIONS_SHORTCUTS)?,
            preparation,
            OperatingMode::Focus,
        );
        let (threadlet, mut client) = start_service_input_with_shortcuts_exact(
            ConfigurationServiceInput {
                direction_value: &direction_value,
                monitor: ConfigurationMonitor::default(),
                capacity_output: 32,
                policy_cutoff: domain::PolicyCutoffKeyboard::AnyKeystroke,
                limit_opening: Instant::now() + Duration::from_secs(5),
            },
            processor.symbols_captured(),
            &[],
            ControlNull,
            ControlNull,
        )?;
        let mut wait_period = ffi_linux::WaitEpoll::new_item()?;
        wait_period.add_to_end(client.descriptor_notice(), 1, false)?;
        keyboard_common::control_positive();
        println!("preparado");
        std::io::stdout().flush()?;
        let upper_bound = Instant::now() + Duration::from_secs(20);
        let mut marks = [None; STEPS.len() + 1];
        let mut codes_own = [None; ASSIGNMENTS.len()];
        for (item_index, step) in STEPS.into_iter().enumerate() {
            let first_element = wait_event(
                &mut client,
                &mut processor,
                step,
                false,
                upper_bound,
                &mut wait_period,
            )?;
            if step.released_resource.is_none() {
                let second_item = wait_event(
                    &mut client,
                    &mut processor,
                    step,
                    true,
                    upper_bound,
                    &mut wait_period,
                )?;
                if first_element.source_code != second_item.source_code
                    || first_element.current_status != second_item.current_status
                {
                    return Err(
                        keyboard_common::failure("teclado.virtual.pareja_no_coincide").into(),
                    );
                }
            } else if let Some(pos) = ASSIGNMENTS.iter().position(|a| a.symbol == step.symbol) {
                if step.released_resource == Some(true) {
                    if codes_own[pos] != Some(first_element.source_code) {
                        return Err(
                            keyboard_common::failure("teclado.virtual.codigo_liberacion").into(),
                        );
                    }
                    codes_own[pos] = None;
                } else {
                    codes_own[pos] = Some(first_element.source_code);
                }
            }
            // The consumer sets the mode limit in order, without restarting held keys.
            match item_index {
                2 => processor.change_mode(OperatingMode::Navigation),
                4 => processor.change_mode(OperatingMode::Sleeping),
                6 => processor.change_mode(OperatingMode::Focus),
                _ => {}
            }
            marks[item_index] = Some(Instant::now());
            println!("{}", step.indicator);
            std::io::stdout().flush()?;
        }
        keyboard_common::wait_marker(&runtime, "permitir-cierre")?;
        threadlet.request_stop()?;
        let end_point = threadlet.wait_until_ready()?;
        if end_point.reason_code != ReasonEndInput::Stop
            || end_point.error_shutdown.is_some()
            || end_point.request_shutdown.0.is_some()
            || end_point.request_shutdown.1.is_some()
            || end_point.error_notice_final.is_some()
            || end_point.crash.is_some()
            || end_point.event_no_published.is_some()
            || end_point.detail.is_some()
        {
            return Err(keyboard_common::failure("teclado.virtual.cierre_servicio").into());
        }
        drop(end_point);
        drop(client);
        processor.restart_service();
        if processor.current_items() != 0 {
            return Err(keyboard_common::failure("teclado.virtual.no_reiniciado").into());
        }
        marks[STEPS.len()] = Some(Instant::now());
        // Local observations, without computing or publishing a latency.
        std::hint::black_box(marks);
        println!("virtuales cerrados");
        std::io::stdout().flush()?;
        Ok(())
    }

    fn wait_event(
        client: &mut Client,
        processor: &mut ProcessorShortcuts<'_>,
        step: Step,
        second_entry: bool,
        upper_bound: Instant,
        wait_period: &mut ffi_linux::WaitEpoll,
    ) -> Outcome<EventKeyboard> {
        while Instant::now() < upper_bound {
            // The processor is measured apart, so that counters are not nested.
            client.consume_notice()?;
            let (delivered_value, reservations_getter) =
                ffi_linux::count_reservations(|| client.next_event());
            assert_eq!(reservations_getter, 0);
            if let Some(delivered_value) = delivered_value? {
                let original = delivered_value.input_event;
                let (outcome, reservations) = ffi_linux::count_reservations(|| {
                    processor.execute_processing(std::hint::black_box(original))
                });
                assert_eq!(
                    reservations, 0,
                    "procesar modificadores virtuales reservó memoria"
                );
                let presented = outcome?;
                if presented.input_event.input_event != original {
                    return Err(keyboard_common::failure("teclado.virtual.evento_alterado").into());
                }
                let released_resource = step.released_resource.unwrap_or(second_entry);
                let unichar = if step.released_resource.is_none() {
                    step.symbol
                } else {
                    0
                };
                if original.symbol != step.symbol
                    || original.released_resource != released_resource
                    || original.source_code == 0
                    || original.unichar != unichar
                    || presented.input_event.modifiers_virtual != step.virtual_devices
                    || presented.operation_mode != step.operation_mode
                    || presented.reader_command
                        != if released_resource {
                            None
                        } else {
                            step.reader_command
                        }
                {
                    eprintln!(
                        "paso={}, evento={original:?}, virtuales={}, esperado={}",
                        step.indicator,
                        presented.input_event.modifiers_virtual,
                        step.virtual_devices
                    );
                    return Err(keyboard_common::failure(
                        "teclado.virtual.evento_o_estado_incorrecto",
                    )
                    .into());
                }
                return Ok(original);
            }
            let remaining = upper_bound
                .checked_duration_since(Instant::now())
                .ok_or_else(|| keyboard_common::failure("teclado.virtual.secuencia_vencida"))?;
            wait_period.wait_until_ready(Some(remaining))?;
        }
        Err(keyboard_common::failure("teclado.virtual.secuencia_vencida").into())
    }
}

#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    linux::execute()
}

#[cfg(not(target_os = "linux"))]
fn main() {}
