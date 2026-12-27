//! Manual key capture probe in headless GNOME.

#[cfg(target_os = "linux")]
#[path = "keyboard_common/mod.rs"]
mod keyboard_common;

#[cfg(target_os = "linux")]
#[global_allocator]
static ALLOCATOR: ffi_linux::AllocatorCounter = ffi_linux::AllocatorCounter;

#[cfg(target_os = "linux")]
#[allow(clippy::result_large_err)] // conserva los errores inline del adaptador.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use infrastructure_wayland::{
        ConfigurationMonitor, ErrorMonitorKeyboard, ErrorReceptionMonitor, MonitorKeyboard,
    };
    use std::io::Write;
    use std::time::{Duration, Instant};

    let runtime = keyboard_common::validate_session_private()?;
    let operation_mode = std::env::var("BLINDTEXT_PRUEBA_CAPTURA")?;
    let overflow = match operation_mode.as_str() {
        "cierre" | "matar" => false,
        "desbordar" => true,
        _ => return Err(keyboard_common::failure("teclado.modo_captura_invalido").into()),
    };
    let direction_value = std::env::var("DBUS_SESSION_BUS_ADDRESS")?;
    let configuration = if overflow {
        ConfigurationMonitor::with_capacity(1)
    } else {
        ConfigurationMonitor::default()
    };
    let keystrokes = [(97_u32, 0_u32)];
    let mut monitor = MonitorKeyboard::open_with_shortcuts_exact(
        &direction_value,
        configuration,
        &[],
        &keystrokes,
        Instant::now() + Duration::from_secs(5),
    )?;

    keyboard_common::control_positive();
    println!("preparado");
    std::io::stdout().flush()?;

    if overflow {
        // The barrier lets the parent verify that the name was released before reading.
        keyboard_common::wait_marker(&runtime, "permitir-lectura")?;
        let outcome = keyboard_common::next_event_measured(&mut monitor);
        if !matches!(
            outcome,
            Err(ErrorMonitorKeyboard::Reception(
                ErrorReceptionMonitor::Overflowed
            ))
        ) {
            return Err(keyboard_common::failure("teclado.desborde_no_diagnosticado").into());
        }
        drop(monitor);
        println!("desbordamiento comprobado");
        return Ok(());
    }

    let upper_bound = Instant::now() + Duration::from_secs(8);
    let mut quantity = 0_u8;
    let mut source_code = 0_u16;
    let mut current_status = 0_u32;
    while quantity < 4 && Instant::now() < upper_bound {
        if let Some(input_event) = keyboard_common::next_event_measured(&mut monitor)? {
            let symbol = if quantity < 2 { 97 } else { 98 };
            keyboard_common::validate_event(
                input_event,
                quantity,
                symbol,
                &mut source_code,
                &mut current_status,
            )?;
            quantity += 1;
            if quantity == 2 {
                println!("a recibida");
                std::io::stdout().flush()?;
            } else if quantity == 4 {
                println!("b recibida");
                std::io::stdout().flush()?;
            }
        } else {
            keyboard_common::wait_a_millisecond(upper_bound);
        }
    }
    if quantity != 4 {
        return Err(keyboard_common::failure("teclado.faltan_eventos").into());
    }
    keyboard_common::wait_marker(&runtime, "permitir-cierre")?;
    monitor.shut()?;
    println!("capturas cerradas");
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn main() {}
