//! Exit the reader with its shortcut (f11.017).

use std::error::Error;
use std::time::Instant;

use domain::ClassAnnouncement;
use infrastructure_speech::ErrorEngineSpeech;

use super::super::ReaderLoop;
use application_layer::waiting_speech::Scope;

impl ReaderLoop {
    /// closes the reader with its shortcut: says «Lector cerrado.» and the run ends when it sounds.
    pub(in super::super) fn close_per_shortcut(&mut self) -> Result<(), Box<dyn Error>> {
        self.commands.exit_request = Some(Instant::now());
        self.announcement.unsaid.leave_if(|_| true);
        self.commands.cause = self.origin_state.of_source(self.indicator.now_ns());
        self.voice.cut_off()?;
        self.voice.assign_cause(self.commands.cause);
        let closed =
            messages::screen_reader::ReaderAnnouncement::Closed.text(self.voice.language());
        match super::super::super::speech_output::announce(
            &mut self.voice,
            closed,
            ClassAnnouncement::Notice,
        ) {
            Ok(()) => {
                self.journal.note(self.commands.cause, closed);
                self.awaited.note_order(Instant::now());
            }
            // the voice takes it as soon as it has room, within the time of the closing
            Err(ErrorEngineSpeech::QueueFull) => self.keep_unsaid(Scope::Anywhere, closed),
            Err(ErrorEngineSpeech::TextLong | ErrorEngineSpeech::TextWithNul) => {
                self.counters.declined_items += 1;
            }
            Err(error) => return Err(error.into()),
        }
        Ok(())
    }
}
