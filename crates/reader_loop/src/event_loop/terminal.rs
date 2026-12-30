//! Hands what the focused terminal writes to the part that joins it, and says each burst.

use crate::LoopError;
use std::time::Instant;

use accessible_mirror::Mirror;
use application_layer::{
    SpeechRefusal,
    keyboard_port::ReceivedKey,
    queries::EventBatch,
    terminal_output::{TypedSpaces, WrittenOutput},
};
use domain::{ChangeText, ClassAnnouncement, ObjectId, ReferenceObject, Role};

use super::ReaderLoop;
use super::text_cursor::MASK_CONTROL;

impl ReaderLoop {
    /// Keeps the terminal and the time of its focus for after draining the keyboard.
    pub(super) fn prepare_terminal_batch(&mut self, focus_from: Option<Instant>) {
        let focus = self.focused_terminal();
        self.announcement.terminal.follow_focus(focus, focus_from);
    }

    /// Remembers which key may appear as echo when the reader's echo is off.
    pub(super) fn record_terminal_key(&mut self, input: &ReceivedKey) {
        let (Some(focus), Some(key)) = (self.focused_terminal(), self.causes.last_key()) else {
            return;
        };
        let character = input.key.character().filter(|character| {
            !character.is_control() && input.key.current_status & MASK_CONTROL == 0
        });
        self.announcement.terminal.note_key(focus, character, key);
    }

    /// Discards the voice accumulated by Control and the older fragments of the same batch.
    pub(super) fn cut_terminal_output(&mut self) {
        let moment = self.causes.last_key().map(|key| key.arrival_ns);
        self.announcement.terminal.cut(moment);
    }

    // Remember that the line of the cursor was said.
    pub(super) fn note_line_heard(&mut self) {
        let terminal = self.focused_terminal();
        self.announcement
            .terminal
            .note_line_heard(terminal, Instant::now());
    }

    // A new key brings its own line and its own output.
    pub(super) fn forget_line_heard(&mut self) {
        let line = self.cursor_text.buffer.as_str();
        self.announcement.terminal.forget_line_heard(line);
    }

    /// Groups the insertions of the focused terminal, and says the spaces that were typed.
    pub(super) fn receive_terminal_output(&mut self) -> Result<(), LoopError> {
        let source = ReferenceObject {
            sender: self.bus.as_str(),
            path: self.path.as_str(),
        };
        let written = self.events.told().filter_map(|(event, hour)| {
            let is_insertion = event.change_of_text() == Some(ChangeText::Insertion);
            let text = event
                .text()
                .filter(|_| event.source == source && is_insertion)?;
            Some(WrittenOutput {
                text,
                hour,
                timestamp: self.marker.nanos_of(hour),
            })
        });
        let spaces =
            self.announcement
                .terminal
                .receive(self.writing.mode, written, Instant::now())?;
        self.say_typed_spaces(spaces)
    }

    // A space has no word that tells it, so each one is said for its key.
    fn say_typed_spaces(&mut self, causes: TypedSpaces) -> Result<(), LoopError> {
        for cause in causes.into_iter().flatten() {
            self.causes.claim(cause);
            self.say_echo(' ', cause)?;
        }
        Ok(())
    }

    /// Says the burst that has rested, once the voice has room for it.
    pub(super) fn advance_terminal_output(&mut self) -> Result<(), LoopError> {
        let deadline = self.announcement.terminal.deadline();
        if deadline.is_none_or(|deadline| Instant::now() < deadline)
            || !self.voice.accepts_terminal_output()
        {
            return Ok(());
        }
        let focus = self.focused_terminal();
        let line = self.cursor_text.buffer.as_str();
        let phrase = self
            .announcement
            .terminal
            .take(focus, line, self.language)?;
        phrase.map_or(Ok(()), |phrase| self.say_output_terminal(phrase.as_str()))
    }

    /// The terminal that has the focus.
    pub(super) fn focused_terminal(&self) -> Option<ObjectId> {
        let mirror = self.live.service_ref().mirror();
        let id = mirror.id_of(self.bus.as_str(), self.path.as_str())?;
        is_terminal(mirror, id)
            .then(|| self.focus_current())
            .flatten()
    }

    // Say a burst after what is being said.
    fn say_output_terminal(&mut self, phrase: &str) -> Result<(), LoopError> {
        let cause = self.causes.new_cause();
        self.voice.assign_cause(cause);
        match self
            .voice
            .announce(phrase, ClassAnnouncement::OutputTerminal)
        {
            Ok(()) => {
                self.journal.note(cause, phrase);
                self.awaited.note_order(Instant::now());
            }
            Err(SpeechRefusal::NoRoom) => self.counters.rejections_queue += 1,
            Err(SpeechRefusal::Unsayable) => {
                self.counters.declined_items += 1;
            }
            Err(error) => return Err(error.into()),
        }
        Ok(())
    }
}

// Tell whether an object is a terminal now, because one that changes may become a password.
fn is_terminal(mirror: &Mirror, object: ObjectId) -> bool {
    mirror
        .accessible_object(object)
        .is_some_and(|view| view.as_domain().role == Role::Terminal)
}

#[cfg(test)]
mod test_suite {
    use super::*;
    use accessible_mirror::test_objects::{declare_old, mirror_with};

    // Nothing that it writes is said once the application tells that it has another role.
    #[test]
    fn an_object_that_changes_is_no_longer_a_terminal() {
        let mut mirror = mirror_with(":1.7", "/terminal", "", Role::Terminal);
        let object = mirror.id_of(":1.7", "/terminal").unwrap();
        assert!(is_terminal(&mirror, object));
        declare_old(&mut mirror, ":1.7", "/terminal", "accessible-role");
        assert!(!is_terminal(&mirror, object));
    }
}
