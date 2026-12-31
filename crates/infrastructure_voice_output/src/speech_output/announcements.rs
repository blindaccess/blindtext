//! Applies reader announcement priorities to speech orders.

use application_layer::{SpeechEngine, SpeechRefusal};
use domain::{ClassAnnouncement, Priority, priority_of};

use super::{SpeechOutput, engine_reader};

impl SpeechOutput {
    // Says the phrase with the priority the reader's announcement table gives it (f11.018).
    pub(super) fn launch_announcement(
        &mut self,
        phrase: &str,
        class_kind: ClassAnnouncement,
    ) -> Result<(), SpeechRefusal> {
        if self.silence.active() {
            return Ok(());
        }
        let waits_for_others = self.unrepeated.is_waiting();
        let precedence = precedence_of(class_kind, waits_for_others);
        if class_kind == ClassAnnouncement::SayAll {
            engine_reader::begin_reading(&mut self.engine, phrase)?;
        } else {
            self.engine.launch(phrase, precedence)?;
            match precedence {
                Priority::Interrupt => {
                    self.memory.forget();
                    self.unrepeated.forget();
                }
                Priority::Replace => self.memory.forget_queued(),
                Priority::Enqueue | Priority::Removal => {}
            }
            if precedence == Priority::Enqueue {
                self.unrepeated.add(self.engine.last_order());
            } else {
                // What it cuts will not sound, so nobody takes the first sound of this one for its own.
                self.causes.keep_first_sound(self.causes.next);
            }
        }
        self.note_cause_of_order();
        let is_reading = class_kind == ClassAnnouncement::SayAll;
        let order = self.engine.last_order();
        self.memory.add(order, phrase, is_reading);
        Ok(())
    }
}

// A window takes the place of the lines of a reading, which are said again. A notification or the
// rest of a control would be lost, so the window waits for them.
const fn precedence_of(class_kind: ClassAnnouncement, waits_for_others: bool) -> Priority {
    match class_kind {
        ClassAnnouncement::WindowWithoutFocus if waits_for_others => Priority::Enqueue,
        _ => priority_of(class_kind),
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    // Closing the reader does not wait for anything, and a window does not lose a notification.
    #[test]
    fn a_window_only_takes_the_place_of_a_reading() {
        let window = ClassAnnouncement::WindowWithoutFocus;
        assert_eq!(precedence_of(window, false), Priority::Replace);
        assert_eq!(precedence_of(window, true), Priority::Enqueue);
        for other in [ClassAnnouncement::Notice, ClassAnnouncement::Focus] {
            assert_eq!(precedence_of(other, true), priority_of(other));
        }
    }
}
