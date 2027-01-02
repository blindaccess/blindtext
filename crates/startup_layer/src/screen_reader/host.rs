//! What this computer answers to the reader.

use application_layer::{HostUnreadable, ReaderHost, voice_choice::VoiceShelf};
use domain::{BatteryLevel, KeyboardLocks, PreferenceValue, ReaderVoice, SystemUsage, VoiceValue};

use super::assembly::take_device_left;

/// The computer where the reader runs, with the preferences of its user.
pub(super) struct ThisComputer;

impl ReaderHost for ThisComputer {
    fn is_end_asked(&self) -> bool {
        // without an answer, the pause of the test ends at once
        ffi_linux::is_termination_pending().unwrap_or(true)
    }

    fn battery(&self) -> Result<Option<BatteryLevel>, HostUnreadable> {
        infrastructure_system::read_battery_level().map_err(|_| HostUnreadable)
    }

    fn usage(&self) -> Result<SystemUsage, HostUnreadable> {
        infrastructure_system::read_usage().map_err(|_| HostUnreadable)
    }

    fn local_offset(&self, seconds: i64) -> Result<i32, HostUnreadable> {
        infrastructure_system::local_offset(seconds).map_err(|_| HostUnreadable)
    }

    fn keyboard_locks(&self) -> KeyboardLocks {
        infrastructure_input::read_keyboard_locks().unwrap_or_default()
    }

    fn has_open_browser(&self) -> bool {
        infrastructure_system::chromium_running()
    }

    fn voices(&self) -> VoiceShelf {
        crate::voice_places::shelf()
    }

    // The reader reads the preference when it starts again.
    fn save_voice(&self, voice: ReaderVoice) -> bool {
        let value = PreferenceValue::Speech(VoiceValue::Engine(voice));
        infrastructure_config::path_of_environment()
            .is_some_and(|path| infrastructure_config::put_in_file(&path, value).is_ok())
    }

    fn take_device_left(&self) -> bool {
        take_device_left()
    }
}
