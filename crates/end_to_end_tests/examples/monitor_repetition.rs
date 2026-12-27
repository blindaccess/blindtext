//! Characterizes real repetitions: the driver holds keys, the probe does not synthesize them.
#![forbid(unsafe_code)]
#[cfg(target_os = "linux")]
#[path = "keyboard_common/mod.rs"]
#[allow(dead_code)]
mod keyboard_common;
#[cfg(target_os = "linux")]
#[global_allocator]
static ALLOCATOR: ffi_linux::AllocatorCounter = ffi_linux::AllocatorCounter;

#[cfg(target_os = "linux")]
mod linux {
    use super::keyboard_common;
    use domain::{OperatingMode, PolicyCutoffKeyboard, ReaderCommand};
    use infrastructure_wayland::keyboard::EventKeyboard;
    use infrastructure_wayland::modifiers::{ProfileKeyboard, prepare_modifiers_reader};
    use infrastructure_wayland::repetition::ConfigurationRepetition;
    use infrastructure_wayland::shortcut_table::{AssociationShortcut, TableShortcuts};
    use infrastructure_wayland::{
        ClientInput, ConfigurationMonitor, ConfigurationServiceInput, EventResolved,
        ProcessorShortcuts, ReasonEndInput, ThreadInput, start_service_input_with_repetition,
        start_service_input_with_shortcuts_exact,
    };
    use std::convert::Infallible;
    use std::error::Error;
    use std::io::Write;
    use std::time::{Duration, Instant};

    type Outcome<T> = Result<T, Box<dyn Error>>;
    type Client = ClientInput<Infallible, Infallible>;
    type Service = (ThreadInput<ControlNull, ControlNull>, Client);
    struct ControlNull;
    impl application_layer::CutoffImmediate for ControlNull {
        type Error = Infallible;
        fn cut_off(&self) -> Result<(), Self::Error> {
            Ok(())
        }
    }

    pub(super) fn execute() -> Outcome<()> {
        let runtime = keyboard_common::validate_session_private()?;
        let direction_value = std::env::var("DBUS_SESSION_BUS_ADDRESS")?;
        let associations = [AssociationShortcut {
            operation_mode: OperatingMode::Focus,
            symbol: 97,
            modifiers_virtual: 1,
            state_xkb: 0,
            reader_command: ReaderCommand::GoToTheCharacterNext,
        }];
        let mut processor = ProcessorShortcuts::new_item(
            TableShortcuts::new_instance(&associations)?,
            prepare_modifiers_reader(ProfileKeyboard::Desktop, false, &[])?,
            OperatingMode::Focus,
        );
        let local =
            std::env::var("BLINDTEXT_REPETICION_LOCAL").is_ok_and(|input_value| input_value == "1");
        let (threadlet, mut client) =
            open_service(&direction_value, processor.symbols_captured(), local)?;
        let mut wait_period = ffi_linux::WaitEpoll::new_item()?;
        wait_period.add_to_end(client.descriptor_notice(), 1, false)?;
        keyboard_common::control_positive();
        indicator("preparado")?;
        let upper_bound = Instant::now() + Duration::from_secs(20);
        let insert = following(&mut client, &mut processor, &mut wait_period, upper_bound)?;
        validate_value(&insert, 0xff63, false, 1, None)?;
        indicator("insert abajo")?;
        sustained(
            &mut client,
            &mut processor,
            &mut wait_period,
            upper_bound,
            true,
            true,
        )?;
        let discharge = following(&mut client, &mut processor, &mut wait_period, upper_bound)?;
        validate_value(&discharge, 0xff63, true, 0, None)?;
        if discharge.input_event.input_event
            != (EventKeyboard {
                released_resource: true,
                ..insert.input_event.input_event
            })
        {
            return Err(keyboard_common::failure("teclado.repeticion.insert_no_coincide").into());
        }
        indicator("insert arriba")?;
        sustained(
            &mut client,
            &mut processor,
            &mut wait_period,
            upper_bound,
            false,
            !local,
        )?;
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
            return Err(keyboard_common::failure("teclado.repeticion.cierre_servicio").into());
        }
        drop(end_point);
        drop(client);
        processor.restart_service();
        if processor.current_items() != 0 {
            return Err(keyboard_common::failure("teclado.repeticion.no_reiniciado").into());
        }
        indicator("repeticion cerrada")
    }

    fn open_service(direction_value: &str, symbols: &[u32], local: bool) -> Outcome<Service> {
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
                symbols,
                &[],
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
            start_service_input_with_shortcuts_exact(
                configuration,
                symbols,
                &[],
                ControlNull,
                ControlNull,
            )?
        };
        Ok(service)
    }

    fn sustained(
        client: &mut Client,
        processor: &mut ProcessorShortcuts<'_>,
        wait_period: &mut ffi_linux::WaitEpoll,
        upper_bound: Instant,
        captured_item: bool,
        require_repetitions: bool,
    ) -> Outcome<()> {
        let (symbol, virtual_devices, reader_command, marks) = if captured_item {
            (
                97,
                1,
                Some(ReaderCommand::GoToTheCharacterNext),
                ["a inicial", "repeticion capturada", "a arriba"],
            )
        } else {
            (98, 0, None, ["b inicial", "repeticion libre", "b libre"])
        };
        let starting = following(client, processor, wait_period, upper_bound)?;
        validate_value(&starting, symbol, false, virtual_devices, reader_command)?;
        indicator(marks[0])?;
        if !require_repetitions {
            indicator("b libre preparada")?;
        }
        let mut repetitions = 0_u32;
        loop {
            let delivered_value = following(client, processor, wait_period, upper_bound)?;
            let original = delivered_value.input_event.input_event;
            validate_value(
                &delivered_value,
                symbol,
                original.released_resource,
                virtual_devices,
                if original.released_resource {
                    None
                } else {
                    reader_command
                },
            )?;
            if original
                != (EventKeyboard {
                    released_resource: original.released_resource,
                    ..starting.input_event.input_event
                })
            {
                return Err(
                    keyboard_common::failure("teclado.repeticion.pareja_no_coincide").into(),
                );
            }
            if original.released_resource {
                if require_repetitions && repetitions < 3 {
                    return Err(keyboard_common::failure("teclado.repeticion.insuficientes").into());
                }
                return indicator(marks[2]);
            }
            repetitions = repetitions.saturating_add(1);
            if require_repetitions && repetitions == 3 {
                indicator(marks[1])?;
            }
        }
    }

    fn validate_value(
        delivered_value: &EventResolved,
        symbol: u32,
        released_resource: bool,
        virtual_devices: u32,
        reader_command: Option<ReaderCommand>,
    ) -> Outcome<()> {
        let original = delivered_value.input_event.input_event;
        let unichar = if symbol == 0xff63 { 0 } else { symbol };
        if original.symbol != symbol
            || original.released_resource != released_resource
            || original.unichar != unichar
            || original.current_status != 0
            || delivered_value.input_event.modifiers_virtual != virtual_devices
            || delivered_value.operation_mode != OperatingMode::Focus
            || delivered_value.reader_command != reader_command
        {
            eprintln!("evento incorrecto: {delivered_value:?}");
            return Err(keyboard_common::failure("teclado.repeticion.evento_incorrecto").into());
        }
        Ok(())
    }

    fn following(
        client: &mut Client,
        processor: &mut ProcessorShortcuts<'_>,
        wait_period: &mut ffi_linux::WaitEpoll,
        upper_bound: Instant,
    ) -> Outcome<EventResolved> {
        loop {
            let remaining = upper_bound
                .checked_duration_since(Instant::now())
                .ok_or_else(|| keyboard_common::failure("teclado.repeticion.secuencia_vencida"))?;
            client.consume_notice()?;
            let (delivered_value, reservations_getter) =
                ffi_linux::count_reservations(|| std::hint::black_box(client.next_event()));
            assert_eq!(reservations_getter, 0, "el getter reservó memoria");
            if let Some(delivered_value) = delivered_value? {
                let original = delivered_value.input_event;
                let there_was_cutoff = delivered_value.result_cutoff.transpose()?.is_some();
                if there_was_cutoff == original.released_resource || original.source_code == 0 {
                    return Err(
                        keyboard_common::failure("teclado.repeticion.corte_o_codigo").into(),
                    );
                }
                let (solved_state, reservations) = ffi_linux::count_reservations(|| {
                    processor.execute_processing(std::hint::black_box(original))
                });
                assert_eq!(reservations, 0, "el procesador reservó memoria");
                let solved_state = solved_state?;
                if solved_state.input_event.input_event != original {
                    return Err(
                        keyboard_common::failure("teclado.repeticion.evento_alterado").into(),
                    );
                }
                return Ok(solved_state);
            }
            wait_period.wait_until_ready(Some(remaining))?;
        }
    }

    fn indicator(spoken_text: &str) -> Outcome<()> {
        println!("{spoken_text}");
        std::io::stdout().flush()?;
        Ok(())
    }
}

#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    linux::execute()
}
#[cfg(not(target_os = "linux"))]
fn main() {}
