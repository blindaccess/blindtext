//! Exit the reader with its shortcut (f11.017).

use crate::LoopError;
use std::time::Instant;

use domain::ClassAnnouncement;

use super::super::ReaderLoop;
use application_layer::{SpeechRefusal, waiting_speech::Scope};

impl ReaderLoop {
    /// closes the reader with its shortcut: says «Lector cerrado.» and the run ends when it sounds.
    pub(in super::super) fn close_per_shortcut(&mut self) -> Result<(), LoopError> {
        self.commands.exit_request = Some(Instant::now());
        self.announcement.unsaid.leave_if(|_| true);
        self.commands.cause = self.desk.causes.of_source(self.desk.marker.now_ns());
        self.voice.cut_off()?;
        self.voice.assign_cause(self.commands.cause);
        let closed = messages::screen_reader::ReaderAnnouncement::Closed.text(self.desk.language);
        match self.voice.announce(closed, ClassAnnouncement::Notice) {
            Ok(()) => {
                self.journal.note(self.commands.cause, closed);
                self.awaited.note_order(Instant::now());
            }
            // the voice takes it as soon as it has room, within the time of the closing
            Err(SpeechRefusal::NoRoom) => self.keep_unsaid(Scope::Anywhere, closed),
            Err(SpeechRefusal::Unsayable) => {
                self.counters.declined_items += 1;
            }
            Err(error) => return Err(error.into()),
        }
        Ok(())
    }
}
