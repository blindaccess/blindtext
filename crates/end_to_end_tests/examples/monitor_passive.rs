//! Manual probe for a headless GNOME test session, without injecting keys.

// Keeps inline monitor errors without altering the contract being checked.
#![allow(clippy::result_large_err)]

#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    linux::execute()
}

#[cfg(not(target_os = "linux"))]
fn main() {}

#[cfg(target_os = "linux")]
#[global_allocator]
static ALLOCATOR: ffi_linux::AllocatorCounter = ffi_linux::AllocatorCounter;

#[cfg(target_os = "linux")]
mod linux {
    use std::time::{Duration, Instant};

    use ffi_linux::count_reservations;
    use infrastructure_wayland::shortcuts::{MasksLock, Shortcuts};
    use infrastructure_wayland::{
        ConfigurationMonitor, ErrorCapacityShortcuts, ErrorMonitorKeyboard, MonitorKeyboard,
    };

    type Outcome = Result<(), Box<dyn std::error::Error>>;

    pub(super) fn execute() -> Outcome {
        let address = std::env::var("DBUS_SESSION_BUS_ADDRESS")?;
        check_second_instance(&address)?;
        // Both empty lists test the RPC without capturing any key, with variants and without them.
        eprintln!("etapa: atajos vacios");
        check_open(open(&address, Shortcuts::default())?)?;
        eprintln!("etapa: variantes vacias");
        let without_keys = Shortcuts::with_locks(&[], &[], MasksLock::default());
        check_open(open(&address, without_keys)?)?;
        check_refusals(&address)?;
        eprintln!("etapa: recuperacion tras fallo");
        wait_name(|limit| {
            MonitorKeyboard::open_resource(&address, ConfigurationMonitor::default(), limit)
        })?
        .shut()?;
        Ok(())
    }

    /// Only one reader has the name of the monitor.
    fn check_second_instance(address: &str) -> Outcome {
        let open_passive = || {
            let limit = Instant::now() + Duration::from_secs(5);
            MonitorKeyboard::open_resource(address, ConfigurationMonitor::default(), limit)
        };
        eprintln!("etapa: apertura pasiva");
        let mut first = open_passive()?;
        check_reading(&mut first)?;
        eprintln!("etapa: segunda instancia ocupada");
        let is_busy = |error: &_| matches!(error, ErrorMonitorKeyboard::Busy);
        expect_error(open_passive(), is_busy, "teclado.probe_segundo_no_ocupado")?;
        first.shut()?;
        Ok(())
    }

    /// Tables that do not fit are refused before any capture is installed.
    fn check_refusals(address: &str) -> Outcome {
        use ErrorCapacityShortcuts as Capacity;
        use ErrorMonitorKeyboard::CapacityShortcuts;
        // The expansion alone exceeds the message: without variants, these 256 pairs fit.
        eprintln!("etapa: rechazo por expansion");
        let masks = MasksLock {
            capital_letters: 2,
            numeric: 16,
        };
        expect_error(
            open(address, Shortcuts::with_locks(&[], &[(97, 0); 256], masks)),
            |error| matches!(error, CapacityShortcuts(Capacity::MessageExceeded { .. })),
            "teclado.probe_variantes_excesivas_aceptadas",
        )?;
        // This list exceeds the storage: it is rejected before connecting or claiming the name.
        eprintln!("etapa: rechazo por capacidad");
        expect_error(
            open(address, Shortcuts::exact(&[0; 4096], &[])),
            |error| matches!(error, CapacityShortcuts(Capacity::CapacityExceeded { .. })),
            "teclado.probe_atajos_excesivos_aceptados",
        )
    }

    fn open(
        address: &str,
        shortcuts: Shortcuts<'_>,
    ) -> Result<MonitorKeyboard, ErrorMonitorKeyboard> {
        let config = ConfigurationMonitor::default();
        wait_name(|limit| MonitorKeyboard::open_with_shortcuts(address, config, shortcuts, limit))
    }

    fn expect_error(
        outcome: Result<MonitorKeyboard, ErrorMonitorKeyboard>,
        is_expected: impl Fn(&ErrorMonitorKeyboard) -> bool,
        unexpected: &'static str,
    ) -> Outcome {
        match outcome {
            Err(error) if is_expected(&error) => Ok(()),
            Err(error) => Err(error.into()),
            Ok(monitor) => {
                monitor.shut()?;
                Err(unexpected.into())
            }
        }
    }

    fn check_open(mut monitor: MonitorKeyboard) -> Outcome {
        check_reading(&mut monitor)?;
        monitor.shut()?;
        Ok(())
    }

    fn check_reading(monitor: &mut MonitorKeyboard) -> Outcome {
        let (_, control) = count_reservations(|| std::hint::black_box(vec![0_u8; 4096]));
        assert!(control > 0);
        let (outcome, reservations) = count_reservations(|| monitor.next_event());
        assert_eq!(reservations, 0);
        outcome?;
        Ok(())
    }

    /// The daemon may process the shutdown after the local socket disappears.
    fn wait_name(
        mut open_resource: impl FnMut(Instant) -> Result<MonitorKeyboard, ErrorMonitorKeyboard>,
    ) -> Result<MonitorKeyboard, ErrorMonitorKeyboard> {
        let limit = Instant::now() + Duration::from_secs(3);
        loop {
            match open_resource(limit) {
                Err(ErrorMonitorKeyboard::Busy) if Instant::now() < limit => {
                    let left = limit.saturating_duration_since(Instant::now());
                    std::thread::park_timeout(Duration::from_millis(10).min(left));
                }
                outcome => return outcome,
            }
        }
    }
}
