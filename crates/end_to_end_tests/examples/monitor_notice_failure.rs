//! Rejection of the observed notifier, via waiting on the results descriptor.

#[cfg(target_os = "linux")]
#[path = "keyboard_common/mod.rs"]
#[allow(dead_code)]
mod keyboard_common;

#[cfg(target_os = "linux")]
#[global_allocator]
static ALLOCATOR: ffi_linux::AllocatorCounter = ffi_linux::AllocatorCounter;

#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::io::Write;
    use std::os::fd::AsFd;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    let _runtime = keyboard_common::validate_session_private()?;
    let notice = Arc::new(ffi_linux::Alarm::new_item()?);
    let fail_operation = Arc::new(AtomicBool::new(false));
    let notice_callback = Arc::clone(&notice);
    let fail_callback = Arc::clone(&fail_operation);
    let direction_value = std::env::var("DBUS_SESSION_BUS_ADDRESS")?;
    let mut monitor = infrastructure_wayland::MonitorKeyboard::open_with_notice(
        &direction_value,
        infrastructure_wayland::ConfigurationMonitor::default(),
        Instant::now() + Duration::from_secs(5),
        move || {
            if fail_callback.load(Ordering::Acquire) {
                Err(std::io::Error::from_raw_os_error(5))
            } else {
                notice_callback.wake().map_err(std::io::Error::from)
            }
        },
    )?;
    let mut wait_period = ffi_linux::WaitEpoll::new_item()?;
    wait_period.add_to_end(notice.as_fd(), 1, false)?;
    wait_period.add_to_end(monitor.descriptor_results_control(), 2, false)?;
    // Clear both notices before checking the channel; no initial replies remain ready.
    notice.consume()?;
    monitor.handle_control(Instant::now(), Duration::from_secs(2))?;
    if keyboard_common::next_event_measured(&mut monitor)?.is_some() {
        return Err(keyboard_common::failure("teclado.evento_antes_del_fallo").into());
    }
    fail_operation.store(true, Ordering::Release);
    println!("preparado");
    std::io::stdout().flush()?;
    wait_failure_notice(&mut monitor, &mut wait_period, &notice)?;
    monitor.shut()?;
    println!("aviso fallido comprobado");
    Ok(())
}

#[cfg(target_os = "linux")]
fn wait_failure_notice(
    monitor: &mut infrastructure_wayland::MonitorKeyboard,
    wait_period: &mut ffi_linux::WaitEpoll,
    notice: &ffi_linux::Alarm,
) -> Result<(), Box<dyn std::error::Error>> {
    use infrastructure_wayland::{ErrorMonitorKeyboard, ErrorReceptionMonitor};
    use std::time::{Duration, Instant};

    let upper_bound = Instant::now() + Duration::from_secs(8);
    loop {
        let remaining = upper_bound
            .checked_duration_since(Instant::now())
            .ok_or_else(|| keyboard_common::failure("teclado.plazo_aviso"))?;
        let mut event_signal = false;
        let mut results = false;
        for input_event in wait_period.wait_until_ready(Some(remaining))? {
            match input_event.token {
                1 => event_signal = true,
                2 => results = true,
                _ => return Err(keyboard_common::failure("teclado.token_epoll_invalido").into()),
            }
        }
        if event_signal {
            notice.consume()?;
        }
        if !results {
            continue;
        }
        // Consume the results notice also on a late wakeup.
        match monitor.handle_control(Instant::now(), Duration::from_secs(2)) {
            Err(
                ErrorMonitorKeyboard::Reception(ErrorReceptionMonitor::Notice(error))
                | ErrorMonitorKeyboard::ReceptionANDShutdown {
                    failure: ErrorReceptionMonitor::Notice(error),
                    ..
                },
            ) if error.errno == Some(5)
                && error.class_kind == std::io::Error::from_raw_os_error(5).kind() =>
            {
                return Ok(());
            }
            Err(error) => return Err(error.into()),
            Ok(_) => {}
        }
        // A late initial notice can wake up before the failure is published. Keep waiting without
        // interpreting a key the callback is still processing.
    }
}

#[cfg(not(target_os = "linux"))]
fn main() {}
