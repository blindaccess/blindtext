//! Helpers for manual keyboard probes.
#![allow(dead_code)] // each probe uses only some of them.

use application_layer::reader_keys::ProcessorShortcuts;
use domain::KeyEvent;
use ffi_linux::count_reservations;
use infrastructure_wayland::shortcuts::Shortcuts;
use infrastructure_wayland::{
    ConfigurationMonitor, EndServiceInput, ErrorMonitorKeyboard, ErrorReceptionMonitor,
    MonitorKeyboard, ReasonEndInput, ThreadInput,
};
use std::error::Error;
use std::hint::black_box;
use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub type Outcome<T = ()> = Result<T, Box<dyn Error>>;

pub fn validate_session_private() -> Result<PathBuf, Box<dyn Error>> {
    let direction_value = std::env::var("DBUS_SESSION_BUS_ADDRESS")?;
    if direction_value.is_empty() {
        return Err(failure("teclado.bus_ausente").into());
    }
    let runtime =
        std::env::var_os("XDG_RUNTIME_DIR").ok_or_else(|| failure("teclado.runtime_ausente"))?;
    let runtime_folder = PathBuf::from(runtime);
    let is_runtime = runtime_folder
        .file_name()
        .is_some_and(|object_name| object_name == "runtime");
    let parent_valid = runtime_folder
        .parent()
        .and_then(std::path::Path::file_name)
        .and_then(|object_name| object_name.to_str())
        .is_some_and(|object_name| object_name.starts_with("blindtext-sesion-monitor-teclado."));
    if !is_runtime || !parent_valid || !runtime_folder.is_dir() {
        return Err(failure("teclado.runtime_no_privado").into());
    }
    Ok(runtime_folder)
}

pub fn failure(source_code: &'static str) -> std::io::Error {
    std::io::Error::other(source_code)
}

/// Fails with the code unless the condition holds.
pub fn require(holds: bool, code: &'static str) -> Result<(), std::io::Error> {
    if holds { Ok(()) } else { Err(failure(code)) }
}

/// Runs an operation that may not reserve memory.
pub fn without_reserving<T>(
    code: &'static str,
    operation: impl FnOnce() -> T,
) -> Result<T, std::io::Error> {
    let (outcome, reservations) = count_reservations(operation);
    require(reservations == 0, code)?;
    Ok(outcome)
}

/// Opens a monitor with its captures and tells the script that it is ready.
#[allow(clippy::result_large_err)] // keeps the errors of the monitor inline.
pub fn open_ready(
    shortcuts: Shortcuts<'_>,
    config: ConfigurationMonitor,
    limit: Instant,
) -> Outcome<MonitorKeyboard> {
    let address = std::env::var("DBUS_SESSION_BUS_ADDRESS")?;
    let monitor = MonitorKeyboard::open_with_shortcuts(&address, config, shortcuts, limit)?;
    control_positive();
    say("preparado")?;
    Ok(monitor)
}

/// Closes the monitor when the script allows it, and tells it.
pub fn close(monitor: MonitorKeyboard, runtime: &std::path::Path, stage: &str) -> Outcome {
    wait_marker(runtime, "permitir-cierre")?;
    monitor.shut()?;
    Ok(say(stage)?)
}

/// Tells a stage to the script that drives the probe.
pub fn say(stage: &str) -> Result<(), std::io::Error> {
    println!("{stage}");
    std::io::stdout().flush()
}

pub fn control_positive() {
    let (_, reservations) = count_reservations(|| black_box(vec![0_u8; 4096]));
    assert!(reservations > 0, "el control no detectó la reserva");
}

#[allow(clippy::result_large_err)] // keeps the variant inline, without translating it or reserving.
pub fn next_event_measured(
    monitor: &mut MonitorKeyboard,
) -> Result<Option<KeyEvent>, ErrorMonitorKeyboard> {
    let (outcome, reservations) = count_reservations(|| monitor.next_event());
    assert_eq!(reservations, 0, "siguiente_evento reservó memoria");
    outcome
}

/// The next event of a monitor, before the deadline.
pub fn wait_event(monitor: &mut MonitorKeyboard, limit: Instant) -> Outcome<KeyEvent> {
    while Instant::now() < limit {
        if let Some(event) = next_event_measured(monitor)? {
            return Ok(event);
        }
        wait_a_millisecond(limit);
    }
    Err(failure("teclado.faltan_eventos").into())
}

/// The press and the release of a letter, as the monitor gives them.
pub fn read_pair(monitor: &mut MonitorKeyboard, symbol: u32, limit: Instant) -> Outcome {
    check_pair(symbol, || wait_event(monitor, limit)).map(drop)
}

/// Two events that must be the press and the release of the same letter; returns the press.
pub fn check_pair(symbol: u32, mut next: impl FnMut() -> Outcome<KeyEvent>) -> Outcome<KeyEvent> {
    let press = next()?;
    require(press.symbol == symbol, "teclado.simbolo_no_esperado")?;
    require(
        !press.released_resource && press.unichar == symbol,
        "teclado.evento_o_orden_incorrecto",
    )?;
    require(press.source_code != 0, "teclado.codigo_cero")?;
    let release = KeyEvent {
        released_resource: true,
        ..press
    };
    require(next()? == release, "teclado.press_release_no_coinciden")?;
    Ok(press)
}

/// Whether more keys came than the monitor can keep.
pub const fn is_overflow(error: &ErrorMonitorKeyboard) -> bool {
    matches!(
        error,
        ErrorMonitorKeyboard::Reception(ErrorReceptionMonitor::Overflowed)
    )
}

/// Reads once the script allows it, and expects the overflow.
pub fn check_overflow(mut monitor: MonitorKeyboard, runtime: &std::path::Path) -> Outcome {
    // This barrier only coordinates the test; it is not part of the production input.
    wait_marker(runtime, "permitir-lectura")?;
    let overflowed = next_event_measured(&mut monitor).is_err_and(|error| is_overflow(&error));
    require(overflowed, "teclado.desborde_no_diagnosticado")?;
    drop(monitor);
    Ok(say("desbordamiento comprobado")?)
}

/// Stops the input service when the script allows it. It must end without any failure, and its
/// processor must forget the keys that were down: this one is pressed again just before.
pub fn close_service<V, A>(
    service: ThreadInput<V, A>,
    processor: &mut ProcessorShortcuts<'_>,
    held: KeyEvent,
    runtime: &std::path::Path,
) -> Outcome
where
    V: application_layer::CutoffImmediate,
    A: application_layer::CutoffImmediate,
{
    wait_marker(runtime, "permitir-cierre")?;
    stop_cleanly(service)?;
    processor.execute_processing(held)?;
    let mask = processor.current_items();
    require(mask != 0, "teclado.modificador_no_retenido")?;
    processor.restart_service();
    require(
        processor.current_items() == 0,
        "teclado.procesador_no_reiniciado",
    )?;
    // one that was only hidden would not count now
    processor.execute_processing(held)?;
    Ok(require(
        processor.current_items() == mask,
        "teclado.procesador_no_reiniciado",
    )?)
}

/// Stops the input service, which must end without any failure.
pub fn stop_cleanly<V, A>(service: ThreadInput<V, A>) -> Outcome
where
    V: application_layer::CutoffImmediate,
    A: application_layer::CutoffImmediate,
{
    service.request_stop()?;
    let end = service.wait_until_ready()?;
    Ok(require(is_clean_stop(&end), "teclado.cierre_del_servicio")?)
}

fn is_clean_stop<V, A>(end: &EndServiceInput<V, A>) -> bool
where
    V: application_layer::CutoffImmediate,
    A: application_layer::CutoffImmediate,
{
    let shutdown_failed = end.error_shutdown.is_some()
        || end.request_shutdown.0.is_some()
        || end.request_shutdown.1.is_some()
        || end.error_notice_final.is_some();
    end.reason_code == ReasonEndInput::Stop
        && !shutdown_failed
        && end.crash.is_none()
        && end.event_no_published.is_none()
        && end.detail.is_none()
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
