//! The keys as the reader receives them, and what it asks of who reads the keyboard.

use std::thread::Thread;

use domain::{KeyEvent, OperatingMode};

/// A key that has already cut the voice, if it had to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReceivedKey {
    pub key: KeyEvent,
    /// The mode of the captures when the key arrived.
    pub captured_mode: OperatingMode,
    pub cut: KeyCut,
    /// The speech in progress answers this key, so the key did not cut it.
    pub answered: bool,
}

/// What the key did to the voice, before anybody looked at which key it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyCut {
    /// It is not one of those that cut.
    NotAsked,
    Done,
    Failed,
}

/// The reading of the keyboard has ended by itself. The code is only for the diagnostics.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("keyboard.ended: {code}")]
pub struct KeyboardEnded {
    pub code: u8,
}

/// Who reads the keyboard could not be told what to capture.
#[derive(Debug, thiserror::Error)]
#[error("keyboard.unreachable: {0}")]
pub struct KeyboardUnreachable(#[from] std::io::Error);

/// The keyboard while the reader has it. Nothing here waits.
pub trait KeyReader {
    /// The next key, or nothing if there is none now.
    ///
    /// # Errors
    /// The reading has ended, and no key will come any more.
    fn next_key(&mut self) -> Result<Option<ReceivedKey>, KeyboardEnded>;

    /// Each key wakes this thread from now on.
    fn wake(&self, reader: Thread);

    /// Leaves the next key to the application, whatever it is.
    ///
    /// # Errors
    /// The request could not be told.
    fn pass_next_key(&self) -> Result<(), KeyboardUnreachable>;

    /// Tells once that the next key will go to the application.
    fn take_pass_confirmation(&self) -> bool;

    /// Tells whether the arrows go through a table, where a held one goes on.
    fn follow_table(&self, active: bool);

    /// Captures the keys of the web cursor, or returns them to the application.
    ///
    /// # Errors
    /// The request could not be told.
    fn request_web_navigation(&self, active: bool) -> Result<(), KeyboardUnreachable>;

    /// Whether the keys of the web cursor are captured, as the desktop has confirmed.
    fn web_navigation_active(&self) -> bool;
}
