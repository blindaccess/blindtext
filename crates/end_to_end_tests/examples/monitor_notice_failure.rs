//! Rejection of the observed notifier, via waiting on the results descriptor.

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
    use ffi_linux::{Alarm, WaitEpoll};
    use infrastructure_wayland::{
        ConfigurationMonitor, ErrorMonitorKeyboard, ErrorReceptionMonitor, MonitorKeyboard,
    };
    use std::io::Error;
    use std::os::fd::AsFd;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    const TOKEN_NOTICE: u64 = 1;
    const TOKEN_RESULTS: u64 = 2;

    struct Probe {
        monitor: MonitorKeyboard,
        notice: Arc<Alarm>,
        wait: WaitEpoll,
        // Once set, the callback of the monitor cannot notify.
        fails: Arc<AtomicBool>,
    }

    pub(super) fn execute() -> Outcome {
        let _runtime = common::validate_session_private()?;
        let mut probe = open()?;
        silence(&mut probe)?;
        probe.fails.store(true, Ordering::Release);
        common::say("preparado")?;
        wait_failure_notice(&mut probe)?;
        probe.monitor.shut()?;
        Ok(common::say("aviso fallido comprobado")?)
    }

    fn silence(probe: &mut Probe) -> Outcome {
        // Clear both notices before checking the channel; no initial replies remain ready.
        probe.notice.consume()?;
        probe
            .monitor
            .handle_control(Instant::now(), Duration::from_secs(2))?;
        let event = common::next_event_measured(&mut probe.monitor)?;
        Ok(common::require(
            event.is_none(),
            "teclado.evento_antes_del_fallo",
        )?)
    }

    fn open() -> Outcome<Probe> {
        let notice = Arc::new(Alarm::new()?);
        let fails = Arc::new(AtomicBool::new(false));
        let (alarm, broken) = (Arc::clone(&notice), Arc::clone(&fails));
        let monitor = MonitorKeyboard::open_with_notice(
            &std::env::var("DBUS_SESSION_BUS_ADDRESS")?,
            ConfigurationMonitor::default(),
            Instant::now() + Duration::from_secs(5),
            move || {
                if broken.load(Ordering::Acquire) {
                    return Err(Error::from_raw_os_error(5));
                }
                alarm.wake().map_err(Error::from)
            },
        )?;
        let wait = WaitEpoll::new()?;
        wait.add_to_end(notice.as_fd(), TOKEN_NOTICE, false)?;
        wait.add_to_end(monitor.descriptor_results_control(), TOKEN_RESULTS, false)?;
        Ok(Probe {
            monitor,
            notice,
            wait,
            fails,
        })
    }

    /// A late initial notice can wake up before the failure is published: the wait goes on without
    /// interpreting a key the callback is still processing.
    fn wait_failure_notice(probe: &mut Probe) -> Outcome {
        let limit = Instant::now() + Duration::from_secs(8);
        while !results_are_ready(probe, limit)? || !tells_the_failure(&mut probe.monitor)? {}
        Ok(())
    }

    /// Waits once, clears the notice of the events and says whether control results came.
    fn results_are_ready(probe: &mut Probe, limit: Instant) -> Outcome<bool> {
        let left = limit
            .checked_duration_since(Instant::now())
            .ok_or_else(|| common::failure("teclado.plazo_aviso"))?;
        let (mut noticed, mut results) = (false, false);
        for event in probe.wait.wait_until_ready(Some(left))? {
            match event.token {
                TOKEN_NOTICE => noticed = true,
                TOKEN_RESULTS => results = true,
                _ => return Err(common::failure("teclado.token_epoll_invalido").into()),
            }
        }
        if noticed {
            probe.notice.consume()?;
        }
        Ok(results)
    }

    /// Consumes the results, and says whether they carry the failure of the callback.
    fn tells_the_failure(monitor: &mut MonitorKeyboard) -> Outcome<bool> {
        match monitor.handle_control(Instant::now(), Duration::from_secs(2)) {
            Ok(_) => Ok(false),
            Err(error) if is_failed_notice(&error) => Ok(true),
            Err(error) => Err(error.into()),
        }
    }

    fn is_failed_notice(error: &ErrorMonitorKeyboard) -> bool {
        let (ErrorMonitorKeyboard::Reception(reception)
        | ErrorMonitorKeyboard::ReceptionANDShutdown {
            failure: reception, ..
        }) = error
        else {
            return false;
        };
        matches!(reception, ErrorReceptionMonitor::Notice(cause)
            if cause.errno == Some(5) && cause.class_kind == Error::from_raw_os_error(5).kind())
    }
}
