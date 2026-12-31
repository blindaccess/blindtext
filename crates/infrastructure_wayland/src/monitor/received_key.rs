//! The keys, each with its place among the answers of the compositor.
//!
//! The compositor first says that it took a table of keys and then sends a key, or the other way
//! round. Both come through the same connection but reach the input thread by separate ways.

use concurrency::Reading;
use domain::KeyEvent;
use infrastructure_dbus::AnswerCount;

use super::{ErrorMonitorKeyboard, MonitorKeyboard, StateMonitor};

/// A key, and how many answers had come before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ReceivedKey {
    pub(crate) event: KeyEvent,
    pub(crate) after: u64,
}

impl ReceivedKey {
    /// Notes a key in the thread that receives both.
    pub(super) fn new(event: KeyEvent, state: &StateMonitor) -> Self {
        let after = state.answers.get().map_or(0, AnswerCount::now);
        Self { event, after }
    }
}

impl MonitorKeyboard {
    /// Removes at most one event; connected and empty is none, closed is an error.
    /// # Errors
    /// Returns terminal protocol, overflow or connection errors.
    pub fn next_event(&mut self) -> Result<Option<KeyEvent>, ErrorMonitorKeyboard> {
        Ok(self.next_received()?.map(|key| key.event))
    }

    /// The next key with its place, once every answer from before it was collected.
    pub(crate) fn next_received(&mut self) -> Result<Option<ReceivedKey>, ErrorMonitorKeyboard> {
        self.check_reception()?;
        self.collect_control()?;
        match self.events.receive() {
            Reading::Element(key) => {
                // The answer may have come between the look above and this key.
                if self.control.control_in_flight.is_some() {
                    self.collect_control()?;
                }
                Ok(Some(key))
            }
            Reading::Blank => Ok(None),
            Reading::Disconnected => {
                self.unsuccessful = true;
                if let Some(threadlet) = &self.threadlet {
                    threadlet.halt()?;
                }
                Err(ErrorMonitorKeyboard::ClosedState)
            }
        }
    }

    /// The place among the answers of the last table that the compositor confirmed. A key after it was
    /// taken by that table.
    pub(crate) const fn last_confirmation(&self) -> u64 {
        self.control.confirmed_at
    }
}
