//! Common implementation of the double-tap probes; does not measure latency.

use crate::keyboard_common;
use infrastructure_wayland::keyboard::EventKeyboard;

#[derive(Clone, Copy)]
pub struct CodesKeyboard {
    pub caps: u16,
    pub escape: u16,
    pub letter: u16,
}

#[allow(clippy::result_large_err)]
pub fn execute(
    codes: Option<CodesKeyboard>,
    notify_second_fast: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    use infrastructure_wayland::modifiers::{AssignmentModifier, ModifiersVirtual};
    use infrastructure_wayland::{ConfigurationMonitor, MonitorKeyboard};
    use std::io::Write;
    use std::time::{Duration, Instant};

    let operation_mode = OperatingMode::from_environment()?;
    let taps_notified = if operation_mode == OperatingMode::Quick && !notify_second_fast {
        1
    } else {
        operation_mode.taps()
    };
    let runtime = keyboard_common::validate_session_private()?;
    let direction_value = std::env::var("DBUS_SESSION_BUS_ADDRESS")?;
    let upper_bound = Instant::now() + Duration::from_secs(20);
    let mut modifiers = ModifiersVirtual::new_item(&[AssignmentModifier {
        symbol: 0xFFE5,
        mask: 2,
    }])?;
    let mut monitor = MonitorKeyboard::open_with_shortcuts_exact(
        &direction_value,
        ConfigurationMonitor::default(),
        &[0xFFE5],
        &[],
        upper_bound,
    )?;
    keyboard_common::control_positive();
    println!("preparado");
    std::io::stdout().flush()?;

    read_escape_barrier(&mut monitor, &mut modifiers, codes, upper_bound)?;
    for item_index in 1..=taps_notified {
        read_caps(&mut monitor, &mut modifiers, codes, upper_bound)?;
        println!("caps {item_index}");
        std::io::stdout().flush()?;
    }
    read_letter(
        &mut monitor,
        &mut modifiers,
        operation_mode.letter_expected(),
        codes,
        upper_bound,
    )?;
    println!("letra recibida");
    std::io::stdout().flush()?;
    keyboard_common::wait_marker(&runtime, "permitir-cierre")?;
    monitor.shut()?;
    modifiers.restart_service();
    if modifiers.current_items() != 0 {
        return Err(keyboard_common::failure("teclado.virtual_no_reiniciado").into());
    }
    println!("doble cerrado");
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OperatingMode {
    Simple,
    Quick,
    Slow,
}

impl OperatingMode {
    fn from_environment() -> Result<Self, std::io::Error> {
        match std::env::var("BLINDTEXT_PRUEBA_CAPTURA").as_deref() {
            Ok("doble-simple") => Ok(Self::Simple),
            Ok("doble-rapido") => Ok(Self::Quick),
            Ok("doble-lento") => Ok(Self::Slow),
            _ => Err(keyboard_common::failure("teclado.modo_invalido")),
        }
    }

    const fn taps(self) -> u8 {
        match self {
            Self::Simple => 1,
            Self::Quick | Self::Slow => 2,
        }
    }

    const fn letter_expected(self) -> u32 {
        match self {
            Self::Quick => 65,
            Self::Simple | Self::Slow => 97,
        }
    }
}

fn read_caps(
    monitor: &mut infrastructure_wayland::MonitorKeyboard,
    modifiers: &mut infrastructure_wayland::modifiers::ModifiersVirtual,
    codes: Option<CodesKeyboard>,
    upper_bound: std::time::Instant,
) -> Result<(), Box<dyn std::error::Error>> {
    let pressure = next_event(monitor, codes.is_some(), upper_bound)?;
    validate_key(pressure, false, codes.map(|codes| codes.caps), 0xFFE5, 0)?;
    let processed_item = process_measured(modifiers, pressure)?;
    if processed_item.input_event != pressure || processed_item.modifiers_virtual != 2 {
        return Err(keyboard_common::failure("teclado.virtual_caps_no_activo").into());
    }

    let discharge = next_event(monitor, codes.is_some(), upper_bound)?;
    validate_key(discharge, true, Some(pressure.source_code), 0xFFE5, 0)?;
    let processed_item = process_measured(modifiers, discharge)?;
    if processed_item.input_event != discharge || processed_item.modifiers_virtual != 0 {
        return Err(keyboard_common::failure("teclado.virtual_caps_no_liberado").into());
    }
    Ok(())
}

fn read_escape_barrier(
    monitor: &mut infrastructure_wayland::MonitorKeyboard,
    modifiers: &mut infrastructure_wayland::modifiers::ModifiersVirtual,
    codes: Option<CodesKeyboard>,
    upper_bound: std::time::Instant,
) -> Result<(), Box<dyn std::error::Error>> {
    let pressure = next_event(monitor, codes.is_some(), upper_bound)?;
    validate_key(pressure, false, codes.map(|codes| codes.escape), 0xFF1B, 27)?;
    let processed_item = process_measured(modifiers, pressure)?;
    if processed_item.input_event != pressure || processed_item.modifiers_virtual != 0 {
        return Err(keyboard_common::failure("teclado.escape_barrera_alterado").into());
    }

    let discharge = next_event(monitor, codes.is_some(), upper_bound)?;
    validate_key(discharge, true, Some(pressure.source_code), 0xFF1B, 27)?;
    let processed_item = process_measured(modifiers, discharge)?;
    if processed_item.input_event != discharge || processed_item.modifiers_virtual != 0 {
        return Err(keyboard_common::failure("teclado.escape_barrera_alterado").into());
    }
    Ok(())
}

fn process_measured(
    modifiers: &mut infrastructure_wayland::modifiers::ModifiersVirtual,
    input_event: EventKeyboard,
) -> Result<infrastructure_wayland::modifiers::EventWithModifiers, Box<dyn std::error::Error>> {
    let (outcome, reservations) =
        ffi_linux::count_reservations(|| modifiers.execute_processing(input_event));
    if reservations != 0 {
        return Err(keyboard_common::failure("teclado.virtual_procesar_reservo").into());
    }
    Ok(outcome?)
}

fn validate_key(
    input_event: EventKeyboard,
    released_resource: bool,
    code_pressed: Option<u16>,
    symbol: u32,
    unichar: u32,
) -> Result<(), std::io::Error> {
    if input_event.released_resource != released_resource
        || input_event.symbol != symbol
        || input_event.unichar != unichar
    {
        return Err(keyboard_common::failure("teclado.evento_propio_invalido"));
    }
    if input_event.source_code == 0
        || code_pressed.is_some_and(|source_code| source_code != input_event.source_code)
    {
        return Err(keyboard_common::failure("teclado.codigo_propio_invalido"));
    }
    Ok(())
}

fn next_event(
    monitor: &mut infrastructure_wayland::MonitorKeyboard,
    register_entry: bool,
    upper_bound: std::time::Instant,
) -> Result<EventKeyboard, Box<dyn std::error::Error>> {
    while std::time::Instant::now() < upper_bound {
        if let Some(input_event) = keyboard_common::next_event_measured(monitor)? {
            if register_entry {
                register_event(input_event);
            }
            return Ok(input_event);
        }
        keyboard_common::wait_a_millisecond(upper_bound);
    }
    Err(keyboard_common::failure("teclado.evento_vencido").into())
}

fn read_letter(
    monitor: &mut infrastructure_wayland::MonitorKeyboard,
    modifiers: &mut infrastructure_wayland::modifiers::ModifiersVirtual,
    symbol: u32,
    codes: Option<CodesKeyboard>,
    upper_bound: std::time::Instant,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut quantity = 0_u8;
    let mut source_code = 0_u16;
    let mut current_status = 0_u32;
    while quantity < 2 && std::time::Instant::now() < upper_bound {
        let Some(input_event) = keyboard_common::next_event_measured(monitor)? else {
            keyboard_common::wait_a_millisecond(upper_bound);
            continue;
        };
        if let Some(codes) = codes {
            register_event(input_event);
            if input_event.source_code != codes.letter {
                return Err(keyboard_common::failure("teclado.codigo_letra_invalido").into());
            }
        }
        let processed_item = process_measured(modifiers, input_event)?;
        if processed_item.input_event != input_event || processed_item.modifiers_virtual != 0 {
            return Err(keyboard_common::failure("teclado.virtual_evento_letra_alterado").into());
        }
        keyboard_common::validate_event(
            input_event,
            quantity,
            symbol,
            &mut source_code,
            &mut current_status,
        )?;
        quantity += 1;
    }
    if quantity != 2 {
        return Err(keyboard_common::failure("teclado.letra_sin_pareja").into());
    }
    Ok(())
}

fn register_event(input_event: EventKeyboard) {
    println!(
        "crudo liberada {} estado {} simbolo {} unichar {} codigo {}",
        input_event.released_resource,
        input_event.current_status,
        input_event.symbol,
        input_event.unichar,
        input_event.source_code
    );
}
