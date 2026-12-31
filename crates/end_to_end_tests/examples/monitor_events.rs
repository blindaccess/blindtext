//! Linux probe for real delivery of press and release through a passive monitor.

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
    use infrastructure_wayland::{ConfigurationMonitor, MonitorKeyboard};
    use std::time::{Duration, Instant};

    pub(super) fn execute() -> Outcome {
        let runtime = common::validate_session_private()?;
        let address = std::env::var("DBUS_SESSION_BUS_ADDRESS")?;
        let overflows = std::env::var("BLINDTEXT_PRUEBA_DESBORDE").is_ok_and(|value| value == "1");
        let config = if overflows {
            ConfigurationMonitor::with_capacity(1)
        } else {
            ConfigurationMonitor::default()
        };
        let limit = Instant::now() + Duration::from_secs(5);
        let mut monitor = MonitorKeyboard::open_resource(&address, config, limit)?;
        common::control_positive();
        common::say("preparado")?;
        if overflows {
            return common::check_overflow(monitor, &runtime);
        }
        let limit = Instant::now() + Duration::from_secs(8);
        common::read_pair(&mut monitor, 97, limit)?;
        monitor.shut()?;
        Ok(common::say("entrega comprobada")?)
    }
}
