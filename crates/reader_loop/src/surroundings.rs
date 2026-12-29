//! What the loop needs from whoever mounts it: the session, the keyboard and the priority of its threads.

use std::any::Any;
use std::io;
use std::thread::Thread;
use std::time::Instant;

use application_layer::{keyboard_port::KeyReader, marks::Key, session_bus::SessionBus};
use concurrency::Consumer;
use domain::KeyboardLocks;

/// Keep diagnostics outside named ownership of the real reader.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ReaderLaunch {
    Diagnostic,
    Standard,
    Replace,
}

/// What surrounds the reader while it runs.
pub struct Surroundings {
    /// The session, or nothing while no connection has been made.
    pub session: Option<Box<dyn SessionBus>>,
    /// Connects again when the session ends the connection.
    pub connect: ConnectSession,
    /// This reader has a name in the session, which another one could take.
    pub has_name: bool,
    pub keyboard: Box<dyn KeyboardSource>,
    pub priority: Box<dyn WorkerPriority>,
}

/// Connects with the session, which wakes that thread, and takes the name of the reader if it is told to.
/// It may take seconds, so it runs in a thread of its own.
pub type ConnectSession = fn(&Thread, bool) -> Result<Box<dyn SessionBus>, SessionRefused>;

/// Why there is no connection with the session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SessionRefused {
    /// Two readers must not speak at once, and the other one started later.
    #[error("session.replaced")]
    Replaced,
    #[error("session.unreachable")]
    Unreachable,
}

/// The keyboard, which is opened again when another reader leaves it.
pub trait KeyboardSource {
    /// Takes the keyboard.
    ///
    /// # Errors
    /// Another reader has it, or it cannot be read.
    fn open(&mut self) -> Result<OpenedKeyboard, KeyboardUnavailable>;

    /// Tells once that no keyboard could be captured, although the reader serves its own.
    fn take_without_keyboard(&mut self, now: Instant) -> bool;

    /// The locks of the keyboard that the reader serves, whose lights do not follow them.
    fn own_locks(&self) -> Option<KeyboardLocks>;

    /// The desktop was updated while it ran, so the keyboard needs a new session.
    fn is_desktop_updated(&self) -> bool;
}

/// A keyboard that the reader has.
pub struct OpenedKeyboard {
    pub reader: Box<dyn KeyReader>,
    /// What reads the keyboard. Dropping it ends the reading.
    pub worker: Box<dyn Any>,
    /// The keys that cut the voice, with their cause.
    pub cuts: Consumer<Key>,
}

/// Why the reader has no keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum KeyboardUnavailable {
    /// Another reader has the keys, and it is the one that speaks.
    #[error("keyboard.taken")]
    Taken,
    #[error("keyboard.unreadable")]
    Unreadable,
}

/// The priority of the threads that lead to speech.
pub trait WorkerPriority {
    /// Tells once that the system left the audio without real time.
    fn take_audio_denied(&self) -> bool;

    /// Gives their short turns back to the threads that were opened later.
    fn restore_slices(&self);
}

/// The service that runs the reader.
pub trait Lifecycle {
    /// Whether the reader has been told to end, and how.
    ///
    /// # Errors
    /// The signals of the process cannot be read.
    fn receive(&self) -> io::Result<Option<SessionEnd>>;

    /// Tells the service that the reader is ready, and then that it goes on.
    ///
    /// # Errors
    /// The service manager does not take it.
    fn check_service(&mut self, audio_connected: bool) -> io::Result<()>;
}

/// Choose whether to exit or rebuild with fresh preferences.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SessionEnd {
    Stop,
    Reload,
    /// Rebuild with the voice that the user has just chosen.
    VoiceChosen,
}
