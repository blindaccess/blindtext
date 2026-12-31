//! Manual probe of the shortcut reconfiguration window.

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
    use infrastructure_wayland::shortcuts::{MasksLock, Shortcuts};
    use infrastructure_wayland::{
        ConfigurationMonitor, ErrorMonitorKeyboard, MonitorKeyboard, StateShortcuts,
    };
    use std::time::{Duration, Instant};

    pub(super) fn execute() -> Outcome {
        let runtime = common::validate_session_private()?;
        let limit = Instant::now() + Duration::from_secs(20);
        let shortcuts = Shortcuts::exact(&[], &[(97, 0)]);
        let mut monitor = common::open_ready(shortcuts, ConfigurationMonitor::default(), limit)?;
        read_both(&mut monitor, "inicial", limit)?;
        common::wait_marker(&runtime, "permitir-reconfigurar")?;
        check_grouping(&mut monitor, limit)?;
        common::say("reconfigurado b")?;
        read_both(&mut monitor, "nueva", limit)?;
        many_updates(&mut monitor, limit)?;
        common::say("muchas actualizaciones confirmadas")?;
        common::close(monitor, &runtime, "agrupacion cerrada")
    }

    fn read_both(monitor: &mut MonitorKeyboard, stage: &str, limit: Instant) -> Outcome {
        for (symbol, letter) in [(97, 'a'), (98, 'b')] {
            common::read_pair(monitor, symbol, limit)?;
            common::say(&format!("{stage} {letter}"))?;
        }
        Ok(())
    }

    /// Three changes inside one window are sent once, when the window of the first one ends.
    fn check_grouping(monitor: &mut MonitorKeyboard, limit: Instant) -> Outcome {
        let start = Instant::now();
        let window = start + Duration::from_millis(10);
        for (symbol, later) in [(97, 0), (99, 5), (98, 9)] {
            schedule(monitor, symbol, start + Duration::from_millis(later))?;
        }
        let is_pending =
            |state: &StateShortcuts| state.sent_items == 0 && state.limit_pending == Some(window);
        let before = state_measured(monitor)?;
        common::require(is_pending(&before), "teclado.ventana_no_conservada")?;
        let early = manage(monitor, start + Duration::from_millis(9))?;
        common::require(is_pending(&early), "teclado.envio_anticipado")?;

        reject_without_change(monitor, before, limit)?;
        check_sending(monitor, window, limit)
    }

    /// Once the window ends there is one single request.
    fn check_sending(monitor: &mut MonitorKeyboard, window: Instant, limit: Instant) -> Outcome {
        wait_until(window, limit)?;
        let sent = manage(monitor, Instant::now())?;
        let is_sent = sent.sent_items == 1 && sent.limit_pending.is_none();
        common::require(is_sent, "teclado.envio_no_confirmado")?;
        wait_confirmation(monitor, 1, limit)
    }

    /// Asks for the capture of one letter.
    fn schedule(monitor: &mut MonitorKeyboard, symbol: u32, now: Instant) -> Outcome {
        let keystrokes = [(symbol, 0)];
        let shortcuts = Shortcuts::exact(&[], &keystrokes);
        common::without_reserving("teclado.programar_reservo", || {
            monitor.schedule_shortcuts(shortcuts, now)
        })??;
        Ok(())
    }

    fn manage(monitor: &mut MonitorKeyboard, now: Instant) -> Outcome<StateShortcuts> {
        Ok(common::without_reserving(
            "teclado.atender_reservo",
            || monitor.handle_shortcuts(now, Duration::from_secs(2)),
        )??)
    }

    fn state_measured(monitor: &MonitorKeyboard) -> Result<StateShortcuts, std::io::Error> {
        common::without_reserving("teclado.estado_reservo", || monitor.state_shortcuts())
    }

    /// Asks for something that does not fit; a reservation is a failure of its own.
    fn refuse(
        monitor: &mut MonitorKeyboard,
        shortcuts: Shortcuts<'_>,
        accepted: &'static str,
    ) -> Outcome {
        let now = Instant::now();
        let outcome = common::without_reserving("teclado.programar_reservo", || {
            monitor.schedule_shortcuts(shortcuts, now)
        })?;
        match outcome {
            Err(ErrorMonitorKeyboard::CapacityShortcuts(_)) => Ok(()),
            Err(error) => Err(error.into()),
            Ok(()) => Err(common::failure(accepted).into()),
        }
    }

    /// What does not fit leaves the pending change as it was.
    fn reject_without_change(
        monitor: &mut MonitorKeyboard,
        previous: StateShortcuts,
        limit: Instant,
    ) -> Outcome {
        refuse(
            monitor,
            Shortcuts::exact(&[0; 257], &[(97, 0)]),
            "teclado.acepto_demasiados_modificadores",
        )?;
        refuse(
            monitor,
            Shortcuts::exact(&[], &[(97, 0); 257]),
            "teclado.acepto_demasiadas_pulsaciones",
        )?;
        let mut table = [(0_u32, 0_u32); 256];
        for (entry, symbol) in table.iter_mut().zip(0..) {
            entry.0 = symbol;
        }
        let masks = MasksLock {
            capital_letters: 2,
            numeric: 16,
        };
        refuse(
            monitor,
            Shortcuts::with_locks(&[], &table, masks),
            "teclado.acepto_expansion_excesiva",
        )?;
        let same = state_measured(monitor)? == previous;
        common::require(same, "teclado.rechazo_altero_estado")?;
        Ok(common::require(
            Instant::now() < limit,
            "teclado.plazo_global",
        )?)
    }

    fn wait_confirmation(monitor: &mut MonitorKeyboard, quantity: u64, limit: Instant) -> Outcome {
        while Instant::now() < limit {
            let event = common::next_event_measured(monitor)?;
            common::require(event.is_none(), "teclado.evento_inesperado_en_control")?;
            let state = state_measured(monitor)?;
            if state.confirmed_items == quantity && !state.in_flight {
                return Ok(());
            }
            common::wait_a_millisecond(limit);
        }
        Err(common::failure("teclado.confirmacion_vencida").into())
    }

    /// Sixteen changes in a row, each one sent and confirmed.
    fn many_updates(monitor: &mut MonitorKeyboard, limit: Instant) -> Outcome {
        for index in 0..16_u64 {
            let symbol = if index.is_multiple_of(2) { 99 } else { 98 };
            let start = Instant::now();
            schedule(monitor, symbol, start)?;
            wait_until(start + Duration::from_millis(10), limit)?;
            let sent = manage(monitor, Instant::now())?.sent_items;
            common::require(sent == index + 2, "teclado.secuencia_envios_incorrecta")?;
            wait_confirmation(monitor, index + 2, limit)?;
        }
        Ok(())
    }

    fn wait_until(goal: Instant, limit: Instant) -> Outcome {
        common::require(goal <= limit, "teclado.plazo_global")?;
        while Instant::now() < goal {
            common::wait_a_millisecond(goal);
        }
        Ok(())
    }
}
