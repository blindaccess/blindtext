//! Manual probe for a headless GNOME test session, without injecting keys.

// Keeps inline monitor errors without altering the contract being checked.
#![allow(clippy::result_large_err)]

#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use infrastructure_wayland::shortcuts::MasksLock;
    use infrastructure_wayland::{
        ConfigurationMonitor, ErrorCapacityShortcuts, ErrorMonitorKeyboard, MonitorKeyboard,
    };
    use std::time::{Duration, Instant};

    let direction_value = std::env::var("DBUS_SESSION_BUS_ADDRESS")?;
    let config = ConfigurationMonitor::default();
    eprintln!("etapa: apertura pasiva");
    let mut first_element = MonitorKeyboard::open_resource(
        &direction_value,
        config,
        Instant::now() + Duration::from_secs(5),
    )?;
    check_reading(&mut first_element)?;
    eprintln!("etapa: segunda instancia ocupada");
    match MonitorKeyboard::open_resource(
        &direction_value,
        config,
        Instant::now() + Duration::from_secs(5),
    ) {
        Err(ErrorMonitorKeyboard::Busy) => {}
        Ok(second_item) => {
            second_item.shut()?;
            return Err("teclado.probe_segundo_no_ocupado".into());
        }
        Err(error) => return Err(error.into()),
    }
    first_element.shut()?;
    // Both empty lists test the RPC without capturing any key.
    eprintln!("etapa: atajos vacios");
    let mut with_shortcuts = wait_name(|upper_bound| {
        MonitorKeyboard::open_with_shortcuts_exact(&direction_value, config, &[], &[], upper_bound)
    })?;
    check_reading(&mut with_shortcuts)?;
    with_shortcuts.shut()?;
    // The empty variants go through the new initial registry without capturing keys.
    eprintln!("etapa: variantes vacias");
    let mut with_locks = wait_name(|upper_bound| {
        MonitorKeyboard::open_with_shortcuts_and_locks(
            &direction_value,
            config,
            &[],
            &[],
            MasksLock::default(),
            upper_bound,
        )
    })?;
    check_reading(&mut with_locks)?;
    with_locks.shut()?;
    // The expansion alone exceeds the message: without variants, these 256 pairs fit. The partial
    // message is not sent and no capture is installed.
    eprintln!("etapa: rechazo por expansion");
    let keystrokes_excessive = [(97, 0); 256];
    match wait_name(|upper_bound| {
        MonitorKeyboard::open_with_shortcuts_and_locks(
            &direction_value,
            config,
            &[],
            &keystrokes_excessive,
            MasksLock {
                capital_letters: 2,
                numeric: 16,
            },
            upper_bound,
        )
    }) {
        Err(ErrorMonitorKeyboard::CapacityShortcuts(ErrorCapacityShortcuts::MessageExceeded {
            ..
        })) => {}
        Ok(unexpected) => {
            unexpected.shut()?;
            return Err("teclado.probe_variantes_excesivas_aceptadas".into());
        }
        Err(error) => return Err(error.into()),
    }
    // This list exceeds the storage: it is rejected before connecting or claiming the name.
    eprintln!("etapa: rechazo por capacidad");
    let modifiers_excessive = [0_u32; 4096];
    match wait_name(|upper_bound| {
        MonitorKeyboard::open_with_shortcuts_exact(
            &direction_value,
            config,
            &modifiers_excessive,
            &[],
            upper_bound,
        )
    }) {
        Err(ErrorMonitorKeyboard::CapacityShortcuts(
            ErrorCapacityShortcuts::CapacityExceeded { .. },
        )) => {}
        Ok(unexpected) => {
            unexpected.shut()?;
            return Err("teclado.probe_atajos_excesivos_aceptados".into());
        }
        Err(error) => return Err(error.into()),
    }
    eprintln!("etapa: recuperacion tras fallo");
    let restored = wait_name(|upper_bound| {
        MonitorKeyboard::open_resource(&direction_value, config, upper_bound)
    })?;
    restored.shut()?;
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn main() {}

#[cfg(target_os = "linux")]
#[global_allocator]
static ALLOCATOR: ffi_linux::AllocatorCounter = ffi_linux::AllocatorCounter;

#[cfg(target_os = "linux")]
fn check_reading(
    monitor: &mut infrastructure_wayland::MonitorKeyboard,
) -> Result<(), Box<dyn std::error::Error>> {
    use ffi_linux::count_reservations;
    let (_, control) = count_reservations(|| std::hint::black_box(vec![0_u8; 4096]));
    assert!(control > 0);
    let (outcome, reservations) = count_reservations(|| monitor.next_event());
    assert_eq!(reservations, 0);
    outcome?;
    Ok(())
}

#[cfg(target_os = "linux")]
fn wait_name(
    mut open_resource: impl FnMut(
        std::time::Instant,
    ) -> Result<
        infrastructure_wayland::MonitorKeyboard,
        infrastructure_wayland::ErrorMonitorKeyboard,
    >,
) -> Result<infrastructure_wayland::MonitorKeyboard, infrastructure_wayland::ErrorMonitorKeyboard> {
    use infrastructure_wayland::ErrorMonitorKeyboard;
    use std::time::{Duration, Instant};

    // The daemon may process the shutdown after the local socket disappears.
    let upper_bound = Instant::now() + Duration::from_secs(3);
    loop {
        match open_resource(upper_bound) {
            Err(ErrorMonitorKeyboard::Busy) if Instant::now() < upper_bound => {
                std::thread::park_timeout(
                    Duration::from_millis(10)
                        .min(upper_bound.saturating_duration_since(Instant::now())),
                );
            }
            outcome => return outcome,
        }
    }
}
