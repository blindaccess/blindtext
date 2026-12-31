//! Manual Linux probe for full keyboard capture.

#[cfg(target_os = "linux")]
#[path = "keyboard_common/mod.rs"]
mod keyboard_common;

#[cfg(target_os = "linux")]
#[global_allocator]
static ALLOCATOR: ffi_linux::AllocatorCounter = ffi_linux::AllocatorCounter;

#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    linux::execute()
}

#[cfg(not(target_os = "linux"))]
fn main() {}

#[cfg(target_os = "linux")]
#[allow(clippy::result_large_err)] // keeps the errors of the monitor inline.
mod linux {
    use crate::keyboard_common::{self as common, Outcome};
    use domain::KeyEvent;
    use infrastructure_wayland::shortcuts::Shortcuts;
    use infrastructure_wayland::{
        ConfigurationMonitor, ErrorMonitorKeyboard, MonitorKeyboard, OperationControlKeyboard,
        StateControlKeyboard,
    };
    use std::path::Path;
    use std::time::{Duration, Instant};

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum OperatingMode {
        ShutdownEvent,
        Kill,
        Overrun,
    }

    impl OperatingMode {
        fn from_environment() -> Result<Self, std::io::Error> {
            match std::env::var("BLINDTEXT_PRUEBA_CAPTURA").as_deref() {
                Ok("total-cierre") => Ok(Self::ShutdownEvent),
                Ok("total-matar") => Ok(Self::Kill),
                Ok("total-desbordar") => Ok(Self::Overrun),
                _ => Err(common::failure("teclado.modo_invalido")),
            }
        }
    }

    pub(super) fn execute() -> Outcome {
        let mode = OperatingMode::from_environment()?;
        let runtime = common::validate_session_private()?;
        let limit = Instant::now() + Duration::from_secs(30);
        let mut monitor = open_capturing(mode, limit)?;
        if mode == OperatingMode::Overrun {
            wait_overflow(monitor, &runtime, limit)?;
            return Ok(common::say("total desbordada")?);
        }
        read_both(&mut monitor, ["a total", "b total"], limit)?;
        // With the capture still held, the script kills this process.
        if mode == OperatingMode::Kill {
            wait_while_captured(&mut monitor, &runtime, "permitir-cierre")?;
            return Ok(());
        }
        check_release(monitor, &runtime, limit)
    }

    /// A monitor that already has the whole keyboard; one that must overrun keeps a single event.
    fn open_capturing(mode: OperatingMode, limit: Instant) -> Outcome<MonitorKeyboard> {
        let capacity = if mode == OperatingMode::Overrun {
            1
        } else {
            256
        };
        let mut monitor = MonitorKeyboard::open_with_shortcuts(
            &std::env::var("DBUS_SESSION_BUS_ADDRESS")?,
            ConfigurationMonitor::with_capacity(capacity),
            Shortcuts::exact(&[], &[(97, 0)]),
            limit,
        )?;
        common::control_positive();
        change_capture(&mut monitor, true, 1, limit)?;
        common::say("preparado")?;
        Ok(monitor)
    }

    /// Without the full capture only the shortcut keeps its key.
    fn check_release(mut monitor: MonitorKeyboard, runtime: &Path, limit: Instant) -> Outcome {
        wait_while_captured(&mut monitor, runtime, "permitir-liberar")?;
        change_capture(&mut monitor, false, 2, limit)?;
        common::say("total liberada")?;
        read_both(&mut monitor, ["atajo vigente", "b libre"], limit)?;
        common::close(monitor, runtime, "total cerrada")
    }

    /// Turns the full capture on or off, and waits for its confirmation.
    fn change_capture(
        monitor: &mut MonitorKeyboard,
        activate: bool,
        quantity: u64,
        limit: Instant,
    ) -> Outcome {
        common::without_reserving("teclado.programar_captura_reservo", || {
            monitor.schedule_capture_total(activate)
        })??;
        let sent = common::without_reserving("teclado.atender_control_reservo", || {
            monitor.handle_control(Instant::now(), Duration::from_secs(2))
        })??;
        let expected = Some(OperationControlKeyboard::CaptureTotal(activate));
        let is_sent = sent.sent_items == quantity && sent.in_flight == expected;
        common::require(is_sent, "teclado.captura_no_enviada")?;
        wait_confirmation(monitor, activate, quantity, limit)
    }

    fn wait_confirmation(
        monitor: &mut MonitorKeyboard,
        activate: bool,
        quantity: u64,
        limit: Instant,
    ) -> Outcome {
        while Instant::now() < limit {
            let event = common::next_event_measured(monitor)?;
            common::require(event.is_none(), "teclado.evento_inesperado_en_control")?;
            let state = common::without_reserving("teclado.estado_control_reservo", || {
                monitor.state_control()
            })?;
            if is_confirmed(&state, activate, quantity) {
                return Ok(());
            }
            common::wait_a_millisecond(limit);
        }
        Err(common::failure("teclado.confirmacion_vencida").into())
    }

    /// The capture is the only operation sent, and nothing is left on its way.
    fn is_confirmed(state: &StateControlKeyboard, activate: bool, quantity: u64) -> bool {
        let shortcuts_untouched =
            state.shortcuts.sent_items == 0 && state.shortcuts.confirmed_items == 0;
        let capture_done = state.capture.confirmed_item == activate
            && state.capture.goal == activate
            && !state.capture.in_flight;
        shortcuts_untouched
            && capture_done
            && state.confirmed_items == quantity
            && state.sent_items == quantity
            && state.in_flight.is_none()
    }

    fn wait_overflow(monitor: MonitorKeyboard, runtime: &Path, limit: Instant) -> Outcome {
        // Renewed until the overflow. Then the monitor is closed at once: its deadline would pass
        // while the script looks at the keyboard, and hide why it ended.
        let mut active = Some(monitor);
        common::wait_marker_with(runtime, "permitir-lectura", || {
            let Some(monitor) = active.as_mut() else {
                return Ok(());
            };
            match monitor.renew_capture_total() {
                Ok(()) => Ok(()),
                Err(error) if common::is_overflow(&error) => active
                    .take()
                    .map_or(Ok(()), MonitorKeyboard::shut)
                    .map_err(|_| common::failure("teclado.cierre")),
                Err(_) => Err(common::failure("teclado.renovacion")),
            }
        })?;
        active.map_or(Ok(()), |monitor| read_overflow(monitor, limit))
    }

    /// The first thing read from a full monitor is its overflow.
    fn read_overflow(mut monitor: MonitorKeyboard, limit: Instant) -> Outcome {
        while Instant::now() < limit {
            match common::next_event_measured(&mut monitor) {
                Err(error) if common::is_overflow(&error) => return Ok(monitor.shut()?),
                Err(error) => return Err(error.into()),
                Ok(Some(_)) => {
                    return Err(common::failure("teclado.evento_antes_del_desbordamiento").into());
                }
                Ok(None) => common::wait_a_millisecond(limit),
            }
        }
        Err(common::failure("teclado.desbordamiento_vencido").into())
    }

    /// Waits for the script without losing the capture, which ends five seconds after its last
    /// renewal.
    fn wait_while_captured(
        monitor: &mut MonitorKeyboard,
        runtime: &Path,
        marker: &str,
    ) -> Result<(), std::io::Error> {
        common::wait_marker_with(runtime, marker, || {
            monitor
                .renew_capture_total()
                .map_err(|_| common::failure("teclado.renovacion"))
        })
    }

    fn read_both(monitor: &mut MonitorKeyboard, stages: [&str; 2], limit: Instant) -> Outcome {
        for (symbol, stage) in [97, 98].into_iter().zip(stages) {
            let mut renewed = Instant::now();
            common::check_pair(symbol, || wait_event_renewing(monitor, &mut renewed, limit))?;
            common::say(stage)?;
        }
        Ok(())
    }

    fn wait_event_renewing(
        monitor: &mut MonitorKeyboard,
        renewed: &mut Instant,
        limit: Instant,
    ) -> Outcome<KeyEvent> {
        while Instant::now() < limit {
            renew_if_due(monitor, renewed)?;
            if let Some(event) = common::next_event_measured(monitor)? {
                return Ok(event);
            }
            common::wait_a_millisecond(limit);
        }
        Err(common::failure("teclado.falta_pareja").into())
    }

    /// Renews a capture that is about to end; a released one has nothing to renew.
    fn renew_if_due(
        monitor: &mut MonitorKeyboard,
        renewed: &mut Instant,
    ) -> Result<(), ErrorMonitorKeyboard> {
        let is_due = renewed.elapsed() >= Duration::from_secs(1);
        if is_due && monitor.state_control().capture.confirmed_item {
            monitor.renew_capture_total()?;
            *renewed = Instant::now();
        }
        Ok(())
    }
}
