//! Reads the observed keyboard states on request.

use std::error::Error;

use messages::keyboard_locks::write_keyboard_locks;

use super::ReaderLoop;

impl ReaderLoop {
    /// Checks the locks, assembles the utterance and speaks it through the command path.
    pub(super) fn say_keyboard_locks(&mut self) -> Result<(), Box<dyn Error>> {
        let cause = self.origin_state.of_source(self.indicator.now_ns());
        let mut locks = infrastructure_input::read_keyboard_locks().unwrap_or_default();
        if let Some(own) = self.own_keyboard_locks() {
            locks.caps_lock = own.caps_lock;
            locks.num_lock = own.num_lock;
        }
        self.phrase.clear();
        let _ = write_keyboard_locks(&mut self.phrase, locks, self.voice.language());
        self.say_response_command(cause)
    }
}
