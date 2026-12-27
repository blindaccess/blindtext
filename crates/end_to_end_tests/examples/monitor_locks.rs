//! Linux probe for explicit learning of lock and capture masks.

#[cfg(target_os = "linux")]
#[path = "keyboard_common/mod.rs"]
#[allow(dead_code)] // el módulo comparte auxiliares con las otras sondas.
mod keyboard_common;

#[cfg(target_os = "linux")]
#[global_allocator]
static ALLOCATOR: ffi_linux::AllocatorCounter = ffi_linux::AllocatorCounter;

#[cfg(target_os = "linux")]
#[allow(clippy::result_large_err)] // conserva los errores inline del monitor.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use infrastructure_wayland::{ConfigurationMonitor, ErrorMonitorKeyboard, MonitorKeyboard};
    use std::io::Write;
    use std::time::{Duration, Instant};

    let runtime = keyboard_common::validate_session_private()?;
    let direction_value = std::env::var("DBUS_SESSION_BUS_ADDRESS")?;
    let configuration = ConfigurationMonitor::default();
    let mut monitor = MonitorKeyboard::open_resource(
        &direction_value,
        configuration,
        Instant::now() + Duration::from_secs(5),
    )?;

    keyboard_common::control_positive();
    println!("preparado");
    std::io::stdout().flush()?;
    let limit_global = Instant::now() + Duration::from_secs(10);

    let states = read_four_pairs(&mut monitor, None, "aprendido", limit_global)?;
    let masks = learn_masks(states)?;
    eprintln!(
        "mascaras aprendidas: mayusculas={:#010x}, numerico={:#010x}",
        masks.capital_letters, masks.numeric
    );
    monitor.shut()?;

    let limit_reopening = Instant::now() + Duration::from_secs(3);
    let keystrokes = [(97_u32, 0_u32), (65_u32, 0_u32)];
    let mut grabs = loop {
        match MonitorKeyboard::open_with_shortcuts(
            &direction_value,
            configuration,
            &[],
            &keystrokes,
            masks,
            limit_reopening,
        ) {
            Ok(monitor) => break monitor,
            Err(ErrorMonitorKeyboard::Busy) if Instant::now() < limit_reopening => {
                keyboard_common::wait_a_millisecond(limit_reopening);
            }
            Err(error) => return Err(error.into()),
        }
    };

    println!("capturas preparadas");
    std::io::stdout().flush()?;
    let limit_capture = Instant::now() + Duration::from_secs(10);
    let captured = read_four_pairs(&mut grabs, Some(&states), "capturada", limit_capture)?;
    if captured != states {
        return Err(keyboard_common::failure("teclado.estados_cambiaron").into());
    }

    keyboard_common::wait_marker(&runtime, "permitir-cierre")?;
    grabs.shut()?;
    println!("bloqueos cerrados");
    Ok(())
}

#[cfg(target_os = "linux")]
fn read_four_pairs(
    monitor: &mut infrastructure_wayland::MonitorKeyboard,
    states_expected: Option<&[u32; 4]>,
    name_prefix: &str,
    upper_bound: std::time::Instant,
) -> Result<[u32; 4], Box<dyn std::error::Error>> {
    use std::io::Write;

    const SYMBOLS: [u32; 4] = [97, 65, 65, 97];
    let mut states = [0_u32; 4];
    for item_index in 0..4_u8 {
        let index_array = usize::from(item_index);
        let symbol = SYMBOLS
            .get(index_array)
            .copied()
            .ok_or_else(|| keyboard_common::failure("teclado.secuencia_excedida"))?;
        let anticipated =
            states_expected.and_then(|input_values| input_values.get(index_array).copied());
        let mask_numeric =
            states_expected.and_then(|input_values| std::num::NonZeroU32::new(input_values[3]));
        let current_status = read_pair(
            monitor,
            symbol,
            anticipated,
            mask_numeric,
            item_index >= 2,
            upper_bound,
        )?;
        let Some(destination) = states.get_mut(index_array) else {
            return Err(keyboard_common::failure("teclado.estado_ausente").into());
        };
        *destination = current_status;
        println!("{name_prefix} {item_index}");
        std::io::stdout().flush()?;
    }
    Ok(states)
}

#[cfg(target_os = "linux")]
#[allow(clippy::result_large_err)] // conserva los errores inline del monitor.
fn read_pair(
    monitor: &mut infrastructure_wayland::MonitorKeyboard,
    symbol_expected: u32,
    state_expected: Option<u32>,
    mask_numeric: Option<std::num::NonZeroU32>,
    numeric_expected: bool,
    upper_bound: std::time::Instant,
) -> Result<u32, Box<dyn std::error::Error>> {
    let mut quantity = 0_u8;
    let mut source_code = 0_u16;
    let mut current_status = 0_u32;
    while quantity < 2 && std::time::Instant::now() < upper_bound {
        if let Some(input_event) = keyboard_common::next_event_measured(monitor)? {
            if !matches!(input_event.symbol, 97 | 65) {
                continue;
            }
            if input_event.symbol != symbol_expected {
                return Err(keyboard_common::failure("teclado.simbolo_no_esperado").into());
            }
            if state_expected.is_some_and(|anticipated| anticipated != input_event.current_status) {
                return Err(keyboard_common::failure("teclado.estado_no_coincide").into());
            }
            if mask_numeric.is_some()
                && input_event.lock_numeric_active(mask_numeric) != Some(numeric_expected)
            {
                return Err(keyboard_common::failure("teclado.numerico_no_coincide").into());
            }
            keyboard_common::validate_event(
                input_event,
                quantity,
                symbol_expected,
                &mut source_code,
                &mut current_status,
            )?;
            quantity += 1;
        } else {
            keyboard_common::wait_a_millisecond(upper_bound);
        }
    }
    if quantity != 2 {
        return Err(keyboard_common::failure("teclado.falta_pareja").into());
    }
    Ok(current_status)
}

#[cfg(target_os = "linux")]
fn learn_masks(
    states: [u32; 4],
) -> Result<infrastructure_wayland::shortcuts::MasksLock, std::io::Error> {
    let [base, capital_letters, both, numeric] = states;
    if base != 0
        || capital_letters == 0
        || numeric == 0
        || (capital_letters & numeric) != 0
        || both != (capital_letters | numeric)
    {
        return Err(keyboard_common::failure("teclado.mascara_bloqueo_invalida"));
    }
    Ok(infrastructure_wayland::shortcuts::MasksLock {
        capital_letters,
        numeric,
    })
}

#[cfg(not(target_os = "linux"))]
fn main() {}
