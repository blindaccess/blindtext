//! Linux probe for explicit learning of lock and capture masks.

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
    use infrastructure_wayland::shortcuts::{MasksLock, Shortcuts};
    use infrastructure_wayland::{ConfigurationMonitor, ErrorMonitorKeyboard, MonitorKeyboard};
    use std::num::NonZeroU32;
    use std::time::{Duration, Instant};

    // The letter as each pair gives it: alone, with capitals, with both locks, with the numeric one.
    const SYMBOLS: [u32; 4] = [97, 65, 65, 97];

    pub(super) fn execute() -> Outcome {
        let runtime = common::validate_session_private()?;
        let address = std::env::var("DBUS_SESSION_BUS_ADDRESS")?;
        let (states, masks) = learn(&address)?;
        let mut grabs = open_with_grabs(&address, masks)?;
        common::say("capturas preparadas")?;
        let limit = Instant::now() + Duration::from_secs(10);
        let captured = read_four_pairs(&mut grabs, Some(&states), "capturada", limit)?;
        common::require(captured == states, "teclado.estados_cambiaron")?;
        common::close(grabs, &runtime, "bloqueos cerrados")
    }

    /// The state of the letter with each combination of locks, and the masks it tells.
    fn learn(address: &str) -> Outcome<([u32; 4], MasksLock)> {
        let config = ConfigurationMonitor::default();
        let limit = Instant::now() + Duration::from_secs(5);
        let mut monitor = MonitorKeyboard::open_resource(address, config, limit)?;
        common::control_positive();
        common::say("preparado")?;

        let limit = Instant::now() + Duration::from_secs(10);
        let states = read_four_pairs(&mut monitor, None, "aprendido", limit)?;
        let masks = learn_masks(states)?;
        eprintln!(
            "mascaras aprendidas: mayusculas={:#010x}, numerico={:#010x}",
            masks.capital_letters, masks.numeric
        );
        monitor.shut()?;
        Ok((states, masks))
    }

    /// The name of the first monitor can take a moment to be free.
    fn open_with_grabs(
        address: &str,
        masks: MasksLock,
    ) -> Result<MonitorKeyboard, ErrorMonitorKeyboard> {
        let limit = Instant::now() + Duration::from_secs(3);
        loop {
            let config = ConfigurationMonitor::default();
            let shortcuts = Shortcuts::with_locks(&[], &[(97, 0), (65, 0)], masks);
            match MonitorKeyboard::open_with_shortcuts(address, config, shortcuts, limit) {
                Err(ErrorMonitorKeyboard::Busy) if Instant::now() < limit => {
                    common::wait_a_millisecond(limit);
                }
                outcome => return outcome,
            }
        }
    }

    /// The state of the letter with each combination of locks.
    fn read_four_pairs(
        monitor: &mut MonitorKeyboard,
        learned: Option<&[u32; 4]>,
        stage: &str,
        limit: Instant,
    ) -> Outcome<[u32; 4]> {
        let mut states = [0_u32; 4];
        for (index, state) in states.iter_mut().enumerate() {
            let press = common::check_pair(SYMBOLS[index], || {
                let event = wait_letter(monitor, limit)?;
                learned.map_or(Ok(()), |learned| check_locks(event, learned, index))?;
                Ok(event)
            })?;
            *state = press.current_status;
            common::say(&format!("{stage} {index}"))?;
        }
        Ok(states)
    }

    /// The next event of the letter; those of the lock keys are not part of the test.
    fn wait_letter(monitor: &mut MonitorKeyboard, limit: Instant) -> Outcome<KeyEvent> {
        loop {
            let event = common::wait_event(monitor, limit)?;
            if matches!(event.symbol, 97 | 65) {
                return Ok(event);
            }
        }
    }

    /// A captured event has the state it had without captures, and tells the numeric lock.
    fn check_locks(
        event: KeyEvent,
        learned: &[u32; 4],
        index: usize,
    ) -> Result<(), std::io::Error> {
        let same = event.current_status == learned[index];
        common::require(same, "teclado.estado_no_coincide")?;
        let mask = NonZeroU32::new(learned[3]);
        let numeric = mask.is_none() || event.lock_numeric_active(mask) == Some(index >= 2);
        common::require(numeric, "teclado.numerico_no_coincide")
    }

    fn learn_masks(states: [u32; 4]) -> Result<MasksLock, std::io::Error> {
        let [base, capital_letters, both, numeric] = states;
        let distinct =
            capital_letters != 0 && numeric != 0 && (capital_letters & numeric) == 0 && base == 0;
        common::require(
            distinct && both == (capital_letters | numeric),
            "teclado.mascara_bloqueo_invalida",
        )?;
        Ok(MasksLock {
            capital_letters,
            numeric,
        })
    }
}
