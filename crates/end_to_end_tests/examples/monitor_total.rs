//! Manual Linux probe for full keyboard capture.

// Inline errors in control and getter; do not introduce a box inside the measured zones.
#![allow(clippy::result_large_err)]

#[cfg(target_os = "linux")]
#[path = "keyboard_common/mod.rs"]
#[allow(dead_code)]
mod keyboard_common;

#[cfg(target_os = "linux")]
#[global_allocator]
static ALLOCATOR: ffi_linux::AllocatorCounter = ffi_linux::AllocatorCounter;

#[cfg(target_os = "linux")]
#[allow(clippy::result_large_err)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use infrastructure_wayland::{ConfigurationMonitor, MonitorKeyboard};
    use std::io::Write;
    use std::time::{Duration, Instant};

    let operation_mode = OperatingMode::from_environment()?;
    let runtime = keyboard_common::validate_session_private()?;
    let direction_value = std::env::var("DBUS_SESSION_BUS_ADDRESS")?;
    let upper_bound = Instant::now() + Duration::from_secs(30);
    let capacity = match operation_mode {
        OperatingMode::Overrun => 1,
        _ => 256,
    };
    let configuration = ConfigurationMonitor::with_capacity(capacity);
    let mut monitor = MonitorKeyboard::open_with_shortcuts_exact(
        &direction_value,
        configuration,
        &[],
        &[(97, 0)],
        upper_bound,
    )?;
    keyboard_common::control_positive();
    schedule_capture(&mut monitor, true)?;
    let first_sending = manage(&mut monitor)?;
    if first_sending.sent_items != 1
        || first_sending.in_flight
            != Some(infrastructure_wayland::OperationControlKeyboard::CaptureTotal(true))
    {
        return Err(keyboard_common::failure("teclado.captura_no_enviada").into());
    }
    wait_confirmation(&mut monitor, true, 1, upper_bound)?;
    println!("preparado");
    std::io::stdout().flush()?;

    if operation_mode == OperatingMode::Overrun {
        wait_overflow(monitor, &runtime, upper_bound)?;
        println!("total desbordada");
        return Ok(());
    }

    read_pair(&mut monitor, 97, upper_bound)?;
    println!("a total");
    std::io::stdout().flush()?;
    read_pair(&mut monitor, 98, upper_bound)?;
    println!("b total");
    std::io::stdout().flush()?;

    if operation_mode == OperatingMode::Kill {
        wait_while_captured(&mut monitor, &runtime, "permitir-cierre")?;
        return Ok(());
    }

    wait_while_captured(&mut monitor, &runtime, "permitir-liberar")?;
    schedule_capture(&mut monitor, false)?;
    let second_sending = manage(&mut monitor)?;
    if second_sending.sent_items != 2
        || second_sending.in_flight
            != Some(infrastructure_wayland::OperationControlKeyboard::CaptureTotal(false))
    {
        return Err(keyboard_common::failure("teclado.liberacion_no_enviada").into());
    }
    wait_confirmation(&mut monitor, false, 2, upper_bound)?;
    println!("total liberada");
    std::io::stdout().flush()?;

    read_pair(&mut monitor, 97, upper_bound)?;
    println!("atajo vigente");
    std::io::stdout().flush()?;
    read_pair(&mut monitor, 98, upper_bound)?;
    println!("b libre");
    std::io::stdout().flush()?;
    keyboard_common::wait_marker(&runtime, "permitir-cierre")?;
    monitor.shut()?;
    println!("total cerrada");
    Ok(())
}

#[cfg(target_os = "linux")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OperatingMode {
    ShutdownEvent,
    Kill,
    Overrun,
}

#[cfg(target_os = "linux")]
impl OperatingMode {
    fn from_environment() -> Result<Self, std::io::Error> {
        match std::env::var("BLINDTEXT_PRUEBA_CAPTURA").as_deref() {
            Ok("total-cierre") => Ok(Self::ShutdownEvent),
            Ok("total-matar") => Ok(Self::Kill),
            Ok("total-desbordar") => Ok(Self::Overrun),
            _ => Err(keyboard_common::failure("teclado.modo_invalido")),
        }
    }
}

#[cfg(target_os = "linux")]
fn schedule_capture(
    monitor: &mut infrastructure_wayland::MonitorKeyboard,
    activate: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let (outcome, reservations) =
        ffi_linux::count_reservations(|| monitor.schedule_capture_total(activate));
    if reservations != 0 {
        return Err(keyboard_common::failure("teclado.programar_captura_reservo").into());
    }
    outcome?;
    Ok(())
}

#[cfg(target_os = "linux")]
fn manage(
    monitor: &mut infrastructure_wayland::MonitorKeyboard,
) -> Result<infrastructure_wayland::StateControlKeyboard, Box<dyn std::error::Error>> {
    let (outcome, reservations) = ffi_linux::count_reservations(|| {
        monitor.handle_control(std::time::Instant::now(), std::time::Duration::from_secs(2))
    });
    if reservations != 0 {
        return Err(keyboard_common::failure("teclado.atender_control_reservo").into());
    }
    Ok(outcome?)
}

#[cfg(target_os = "linux")]
fn state_control_measured(
    monitor: &infrastructure_wayland::MonitorKeyboard,
) -> Result<infrastructure_wayland::StateControlKeyboard, std::io::Error> {
    let (current_status, reservations) = ffi_linux::count_reservations(|| monitor.state_control());
    if reservations != 0 {
        return Err(keyboard_common::failure("teclado.estado_control_reservo"));
    }
    Ok(current_status)
}

#[cfg(target_os = "linux")]
fn wait_confirmation(
    monitor: &mut infrastructure_wayland::MonitorKeyboard,
    activate: bool,
    quantity: u64,
    upper_bound: std::time::Instant,
) -> Result<(), Box<dyn std::error::Error>> {
    while std::time::Instant::now() < upper_bound {
        if keyboard_common::next_event_measured(monitor)?.is_some() {
            return Err(keyboard_common::failure("teclado.evento_inesperado_en_control").into());
        }
        let current_status = state_control_measured(monitor)?;
        if current_status.confirmed_items == quantity
            && current_status.sent_items == quantity
            && current_status.in_flight.is_none()
            && current_status.capture.confirmed_item == activate
            && current_status.capture.goal == activate
            && !current_status.capture.in_flight
            && current_status.shortcuts.sent_items == 0
            && current_status.shortcuts.confirmed_items == 0
        {
            return Ok(());
        }
        keyboard_common::wait_a_millisecond(upper_bound);
    }
    Err(keyboard_common::failure("teclado.confirmacion_vencida").into())
}

#[cfg(target_os = "linux")]
fn wait_overflow(
    monitor: infrastructure_wayland::MonitorKeyboard,
    runtime: &std::path::Path,
    upper_bound: std::time::Instant,
) -> Result<(), Box<dyn std::error::Error>> {
    // Renewed until the overflow. Then the monitor is closed at once: its deadline would pass while the
    // script looks at the keyboard, and hide why it ended.
    let mut active = Some(monitor);
    keyboard_common::wait_marker_with(runtime, "permitir-lectura", || {
        let Some(monitor) = active.as_mut() else {
            return Ok(());
        };
        match monitor.renew_capture_total() {
            Ok(()) => Ok(()),
            Err(error) if is_overflow(&error) => active.take().map_or(Ok(()), |monitor| {
                monitor
                    .shut()
                    .map_err(|_| keyboard_common::failure("teclado.cierre"))
            }),
            Err(_) => Err(keyboard_common::failure("teclado.renovacion")),
        }
    })?;
    let Some(mut monitor) = active else {
        return Ok(());
    };
    while std::time::Instant::now() < upper_bound {
        match keyboard_common::next_event_measured(&mut monitor) {
            Err(error) if is_overflow(&error) => return Ok(monitor.shut()?),
            Err(error) => return Err(error.into()),
            Ok(Some(_)) => {
                return Err(
                    keyboard_common::failure("teclado.evento_antes_del_desbordamiento").into(),
                );
            }
            Ok(None) => keyboard_common::wait_a_millisecond(upper_bound),
        }
    }
    Err(keyboard_common::failure("teclado.desbordamiento_vencido").into())
}

// Whether more keys came than the monitor can keep.
#[cfg(target_os = "linux")]
const fn is_overflow(error: &infrastructure_wayland::ErrorMonitorKeyboard) -> bool {
    matches!(
        error,
        infrastructure_wayland::ErrorMonitorKeyboard::Reception(
            infrastructure_wayland::ErrorReceptionMonitor::Overflowed
        )
    )
}

// Wait for the script without losing the capture, which ends five seconds after its last renewal.
#[cfg(target_os = "linux")]
fn wait_while_captured(
    monitor: &mut infrastructure_wayland::MonitorKeyboard,
    runtime: &std::path::Path,
    marker: &str,
) -> Result<(), std::io::Error> {
    keyboard_common::wait_marker_with(runtime, marker, || {
        monitor
            .renew_capture_total()
            .map_err(|_| keyboard_common::failure("teclado.renovacion"))
    })
}

// Renew a capture that is about to end; a released one has nothing to renew.
#[cfg(target_os = "linux")]
fn renew_if_due(
    monitor: &mut infrastructure_wayland::MonitorKeyboard,
    renewed: &mut std::time::Instant,
) -> Result<(), Box<dyn std::error::Error>> {
    if renewed.elapsed() >= std::time::Duration::from_secs(1)
        && monitor.state_control().capture.confirmed_item
    {
        monitor.renew_capture_total()?;
        *renewed = std::time::Instant::now();
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn read_pair(
    monitor: &mut infrastructure_wayland::MonitorKeyboard,
    symbol: u32,
    upper_bound: std::time::Instant,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut quantity = 0_u8;
    let mut source_code = 0_u16;
    let mut current_status = 0_u32;
    let mut renewed = std::time::Instant::now();
    while quantity < 2 && std::time::Instant::now() < upper_bound {
        renew_if_due(monitor, &mut renewed)?;
        if let Some(input_event) = keyboard_common::next_event_measured(monitor)? {
            if input_event.symbol != symbol {
                return Err(keyboard_common::failure("teclado.simbolo_no_esperado").into());
            }
            keyboard_common::validate_event(
                input_event,
                quantity,
                symbol,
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
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn main() {}
