//! Reads the observed keyboard states on request.

use crate::LoopError;
use messages::keyboard_locks::write_keyboard_locks;

use super::ReaderLoop;

impl ReaderLoop {
    /// Checks the locks, assembles the utterance and speaks it through the command path.
    pub(super) fn say_keyboard_locks(&mut self) -> Result<(), LoopError> {
        let cause = self.desk.causes.of_source(self.desk.marker.now_ns());
        let locks = self.current_locks();
        self.desk.phrase.clear();
        let _ = write_keyboard_locks(&mut self.desk.phrase, locks, self.desk.language);
        self.say_response_command(cause)
    }
}
