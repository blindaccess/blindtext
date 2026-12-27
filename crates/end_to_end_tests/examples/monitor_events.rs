//! Linux probe for real delivery of press and release through a passive monitor.

#[cfg(target_os = "linux")]
#[path = "keyboard_common/mod.rs"]
mod keyboard_common;

#[cfg(target_os = "linux")]
#[global_allocator]
static ALLOCATOR: ffi_linux::AllocatorCounter = ffi_linux::AllocatorCounter;

#[cfg(target_os = "linux")]
#[allow(clippy::result_large_err)] // conserva el error inline de la recepción.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use infrastructure_wayland::{
        ConfigurationMonitor, ErrorMonitorKeyboard, ErrorReceptionMonitor, MonitorKeyboard,
    };
    use std::io::Write;
    use std::time::{Duration, Instant};

    let runtime = keyboard_common::validate_session_private()?;
    let direction_value = std::env::var("DBUS_SESSION_BUS_ADDRESS")?;
    let test_overflow =
        std::env::var_os("BLINDTEXT_PRUEBA_DESBORDE").is_some_and(|input_value| input_value == "1");
    let configuration = if test_overflow {
        ConfigurationMonitor::with_capacity(1)
    } else {
        ConfigurationMonitor::default()
    };
    let mut monitor = MonitorKeyboard::open_resource(
        &direction_value,
        configuration,
        Instant::now() + Duration::from_secs(5),
    )?;

    keyboard_common::control_positive();
    println!("preparado");
    std::io::stdout().flush()?;

    if test_overflow {
        // This barrier only coordinates the test; it is not part of the production input.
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
    while quantity < 2 && Instant::now() < upper_bound {
        if let Some(input_event) = keyboard_common::next_event_measured(&mut monitor)? {
            keyboard_common::validate_event(
                input_event,
                quantity,
                97,
                &mut source_code,
                &mut current_status,
            )?;
            quantity += 1;
        } else {
            keyboard_common::wait_a_millisecond(upper_bound);
        }
    }
    if quantity != 2 {
        return Err(keyboard_common::failure("teclado.faltan_eventos").into());
    }
    monitor.shut()?;
    println!("entrega comprobada");
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn main() {}
