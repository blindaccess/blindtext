//! Manual key capture probe in headless GNOME.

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
    use infrastructure_wayland::shortcuts::Shortcuts;
    use infrastructure_wayland::{ConfigurationMonitor, MonitorKeyboard};
    use std::path::Path;
    use std::time::{Duration, Instant};

    pub(super) fn execute() -> Outcome {
        let runtime = common::validate_session_private()?;
        let overflows = match std::env::var("BLINDTEXT_PRUEBA_CAPTURA")?.as_str() {
            "cierre" | "matar" => false,
            "desbordar" => true,
            _ => return Err(common::failure("teclado.modo_captura_invalido").into()),
        };
        let config = if overflows {
            ConfigurationMonitor::with_capacity(1)
        } else {
            ConfigurationMonitor::default()
        };
        let limit = Instant::now() + Duration::from_secs(5);
        let monitor = common::open_ready(Shortcuts::exact(&[], &[(97, 0)]), config, limit)?;
        if overflows {
            return common::check_overflow(monitor, &runtime);
        }
        read_letters(monitor, &runtime)
    }

    /// The captured letter and the free one reach the monitor.
    fn read_letters(mut monitor: MonitorKeyboard, runtime: &Path) -> Outcome {
        let limit = Instant::now() + Duration::from_secs(8);
        common::read_pair(&mut monitor, 97, limit)?;
        common::say("a recibida")?;
        common::read_pair(&mut monitor, 98, limit)?;
        common::say("b recibida")?;
        common::close(monitor, runtime, "capturas cerradas")
    }
}
