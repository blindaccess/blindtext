//! What the reader asks of the computer where it runs, and of whoever mounted it.

use domain::{BatteryLevel, KeyboardLocks, ReaderVoice, SystemUsage};

use crate::voice_choice::VoiceShelf;

/// The computer did not give what was asked, or gave something that nobody understands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("host.unreadable")]
pub struct HostUnreadable;

/// Questions out of the path of a key. Another thread may ask some of them.
pub trait ReaderHost: Sync {
    /// The charge of the main battery, or nothing if there is none.
    ///
    /// # Errors
    /// It cannot be read.
    fn battery(&self) -> Result<Option<BatteryLevel>, HostUnreadable>;

    /// The load of the processor and the memory in use.
    ///
    /// # Errors
    /// It cannot be read.
    fn usage(&self) -> Result<SystemUsage, HostUnreadable>;

    /// The seconds between the zone of the user and UTC at this moment.
    ///
    /// # Errors
    /// The zone cannot be read.
    fn local_offset(&self, seconds: i64) -> Result<i32, HostUnreadable>;

    /// The locks that the lights of the keyboards tell. What cannot be read is unknown.
    fn keyboard_locks(&self) -> KeyboardLocks;

    /// Whether a browser is running that only looks for a reader when it starts. It may take its time.
    fn has_open_browser(&self) -> bool;

    /// Every voice that there is now. It looks at the folders, so it may take its time.
    fn voices(&self) -> VoiceShelf;

    /// Keeps the voice for the next start. Tells whether it could.
    fn save_voice(&self, voice: ReaderVoice) -> bool;

    /// Tells once that the voice has left the device that was asked for it.
    fn take_device_left(&self) -> bool;

    /// Whether somebody has asked the reader to close and it has not looked at it yet.
    fn is_end_asked(&self) -> bool;
}
