//! Real time, affinity, pm qos, systemd, logind and session settings (gsettings).

#![forbid(unsafe_code)]

// Detect browser processes only when startup enabled accessibility.
#[cfg(target_os = "linux")]
mod browser;
#[cfg(target_os = "linux")]
pub use browser::chromium_running;

mod energy;
mod gsettings_preferences;
mod local_zone;
mod orca_autostart;
mod orca_preferences;
mod system_status;
// Report the Linux user service lifecycle.
#[cfg(target_os = "linux")]
mod systemd_notify;
pub use energy::{read_source_energy, read_source_energy_in};
pub use gsettings_preferences::{
    ExecutorOrder, ExecutorProcess, OutputOrder, SettingsGsettings, TIMEOUT_GSETTINGS,
};
pub use local_zone::{local_offset, local_offset_in};
pub use orca_autostart::AutostartOrcaXdg;
pub use orca_preferences::{OrcaImportError, read_orca_preferences};
pub use system_status::{read_battery_level, read_battery_level_in, read_usage, read_usage_in};
#[cfg(target_os = "linux")]
pub use systemd_notify::SystemdNotify;
