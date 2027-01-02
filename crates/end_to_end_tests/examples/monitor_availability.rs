//! Linux probe for availability and monitor opening errors.

#[cfg(target_os = "linux")]
#[path = "keyboard_common/mod.rs"]
mod keyboard_common;

#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use infrastructure_wayland::{ConfigurationMonitor, MonitorKeyboard};
    use std::time::{Duration, Instant};

    let operation_mode = OperatingMode::from_environment()?;
    keyboard_common::validate_session_private()?;
    let direction_value = std::env::var("DBUS_SESSION_BUS_ADDRESS")?;
    let duration = if operation_mode == OperatingMode::Deadline {
        Duration::from_millis(500)
    } else {
        Duration::from_secs(2)
    };
    let limit = Instant::now() + duration;
    let outcome =
        MonitorKeyboard::open_resource(&direction_value, ConfigurationMonitor::default(), limit);
    let ended = Instant::now();

    // a wait that ends before its time did not wait for the answer
    if operation_mode == OperatingMode::Deadline && ended < limit {
        return Err(keyboard_common::failure("teclado.plazo_anticipado").into());
    }
    tell(operation_mode, outcome)
}

/// Says that the monitor was refused, if it was for the reason of this case.
#[cfg(target_os = "linux")]
fn tell(
    operation_mode: OperatingMode,
    outcome: Result<
        infrastructure_wayland::MonitorKeyboard,
        infrastructure_wayland::ErrorMonitorKeyboard,
    >,
) -> Result<(), Box<dyn std::error::Error>> {
    match outcome {
        Err(error) if operation_mode.anticipated(&error) => {
            println!("monitor rechazado: {}", operation_mode.object_name());
            Ok(())
        }
        Err(error) => {
            eprintln!("error inesperado: {error:?}");
            Err(keyboard_common::failure("teclado.error_apertura_no_esperado").into())
        }
        Ok(monitor) => {
            monitor.shut()?;
            Err(keyboard_common::failure("teclado.monitor_aceptado").into())
        }
    }
}

#[cfg(target_os = "linux")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OperatingMode {
    Absent,
    Identity,
    WithoutInterface,
    DeniedAccess,
    Deadline,
    Originator,
}

#[cfg(target_os = "linux")]
impl OperatingMode {
    fn from_environment() -> Result<Self, std::io::Error> {
        match std::env::var("BLINDTEXT_PRUEBA_DISPONIBILIDAD").as_deref() {
            Ok("ausente") => Ok(Self::Absent),
            Ok("identidad") => Ok(Self::Identity),
            Ok("sin-interfaz") => Ok(Self::WithoutInterface),
            Ok("negado") => Ok(Self::DeniedAccess),
            Ok("plazo") => Ok(Self::Deadline),
            Ok("remitente") => Ok(Self::Originator),
            _ => Err(keyboard_common::failure("teclado.modo_invalido")),
        }
    }

    const fn object_name(self) -> &'static str {
        match self {
            Self::Absent => "ausente",
            Self::Identity => "identidad",
            Self::WithoutInterface => "sin-interfaz",
            Self::DeniedAccess => "negado",
            Self::Deadline => "plazo",
            Self::Originator => "remitente",
        }
    }

    fn anticipated(self, error: &infrastructure_wayland::ErrorMonitorKeyboard) -> bool {
        use infrastructure_wayland::ErrorMonitorKeyboard as Error;

        match (self, error) {
            (Self::Absent, Error::ManagerAbsent(remote)) => {
                remote.object_name == "org.freedesktop.DBus.Error.NameHasNoOwner"
            }
            (Self::WithoutInterface, Error::MonitorNoAvailable(remote)) => {
                remote.object_name == "org.freedesktop.DBus.Error.UnknownMethod"
            }
            (Self::DeniedAccess, Error::Remote(remote)) => {
                remote.object_name == "org.freedesktop.DBus.Error.AccessDenied"
            }
            (
                Self::Identity,
                Error::IdentityCompositor {
                    source_object: infrastructure_wayland::ErrorIdentityCompositor::NoAllowed,
                    close_out: None,
                },
            )
            | (Self::Deadline, Error::Deadline)
            | (Self::Originator, Error::SenderResponseUnexpected) => true,
            _ => false,
        }
    }
}

#[cfg(not(target_os = "linux"))]
fn main() {}
