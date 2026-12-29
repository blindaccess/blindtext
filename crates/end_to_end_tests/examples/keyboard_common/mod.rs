//! Helpers for manual keyboard probes.

use ffi_linux::count_reservations;
use infrastructure_wayland::ErrorMonitorKeyboard;
use infrastructure_wayland::{MonitorKeyboard, keyboard::EventKeyboard};
use std::error::Error;
use std::hint::black_box;
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub fn validate_session_private() -> Result<PathBuf, Box<dyn Error>> {
    let direction_value = std::env::var("DBUS_SESSION_BUS_ADDRESS")?;
    if direction_value.is_empty() {
        return Err(failure("teclado.bus_ausente").into());
    }
    let runtime =
        std::env::var_os("XDG_RUNTIME_DIR").ok_or_else(|| failure("teclado.runtime_ausente"))?;
    let file_path = PathBuf::from(runtime);
    let is_runtime = file_path
        .file_name()
        .is_some_and(|object_name| object_name == "runtime");
    let parent_valid = file_path
        .parent()
        .and_then(std::path::Path::file_name)
        .and_then(|object_name| object_name.to_str())
        .is_some_and(|object_name| object_name.starts_with("blindtext-sesion-monitor-teclado."));
    if !is_runtime || !parent_valid || !file_path.is_dir() {
        return Err(failure("teclado.runtime_no_privado").into());
    }
    Ok(file_path)
}

pub fn failure(source_code: &'static str) -> std::io::Error {
    std::io::Error::other(source_code)
}

pub fn control_positive() {
    let (_, reservations) = count_reservations(|| black_box(vec![0_u8; 4096]));
    assert!(reservations > 0, "el control no detectó la reserva");
}

#[allow(clippy::result_large_err)] // keeps the variant inline, without translating it or reserving.
pub fn next_event_measured(
    monitor: &mut MonitorKeyboard,
) -> Result<Option<EventKeyboard>, ErrorMonitorKeyboard> {
    let (outcome, reservations) = count_reservations(|| monitor.next_event());
    assert_eq!(reservations, 0, "siguiente_evento reservó memoria");
    outcome
}

pub fn validate_event(
    input_event: EventKeyboard,
    item_index: u8,
    symbol: u32,
    source_code: &mut u16,
    current_status: &mut u32,
) -> Result<(), std::io::Error> {
    let released_expected = !item_index.is_multiple_of(2);
    if input_event.released_resource != released_expected
        || input_event.symbol != symbol
        || input_event.unichar != symbol
    {
        return Err(failure("teclado.evento_o_orden_incorrecto"));
    }
    if input_event.source_code == 0 {
        return Err(failure("teclado.codigo_cero"));
    }
    if !released_expected {
        *source_code = input_event.source_code;
        *current_status = input_event.current_status;
    } else if input_event.source_code != *source_code
        || input_event.current_status != *current_status
    {
        return Err(failure("teclado.press_release_no_coinciden"));
    }
    Ok(())
}

pub fn wait_marker(runtime: &std::path::Path, object_name: &str) -> Result<(), std::io::Error> {
    wait_marker_with(runtime, object_name, || Ok(()))
}

/// The same, with some work each second, as the renewal of a capture.
pub fn wait_marker_with(
    runtime: &std::path::Path,
    object_name: &str,
    mut each_second: impl FnMut() -> Result<(), std::io::Error>,
) -> Result<(), std::io::Error> {
    let mut next = Instant::now();
    let indicator = runtime.join(object_name);
    let upper_bound = Instant::now() + Duration::from_secs(8);
    while Instant::now() < upper_bound {
        if Instant::now() >= next {
            each_second()?;
            next += Duration::from_secs(1);
        }
        if indicator.is_file() {
            return Ok(());
        }
        let remainder = upper_bound.saturating_duration_since(Instant::now());
        if remainder.is_zero() {
            break;
        }
        std::thread::park_timeout(Duration::from_millis(1).min(remainder));
    }
    Err(failure("teclado.marcador_vencido"))
}

pub fn wait_a_millisecond(upper_bound: Instant) {
    let remainder = upper_bound.saturating_duration_since(Instant::now());
    if !remainder.is_zero() {
        std::thread::park_timeout(Duration::from_millis(1).min(remainder));
    }
}
