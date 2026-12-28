//! Applies reader announcement priorities to speech orders.

use application_layer::SpeechEngine;
use domain::{ClassAnnouncement, Priority, priority_of};
use infrastructure_speech::ErrorEngineSpeech;

use super::SpeechOutput;

/// Says the phrase with the priority the reader's announcement table gives it (f11.018).
///
/// # Errors
/// The engine rejected the text or is closed.
pub(in crate::screen_reader) fn announce(
    voice: &mut SpeechOutput,
    phrase: &str,
    class_kind: ClassAnnouncement,
) -> Result<(), ErrorEngineSpeech> {
    if voice.silence.active() {
        return Ok(());
    }
    let waits_for_others = voice.last_unrepeated > voice.last_started;
    let precedence = precedence_of(class_kind, waits_for_others);
    if class_kind == ClassAnnouncement::SayAll {
        infrastructure_speech::engine_reader::begin_reading(&mut voice.engine, phrase)?;
    } else {
        voice.engine.launch(phrase, precedence)?;
        match precedence {
            Priority::Interrupt => voice.memory.forget(),
            Priority::Replace => voice.memory.forget_queued(),
            Priority::Enqueue | Priority::Removal => {}
        }
        if precedence == Priority::Enqueue {
            voice.last_unrepeated = voice.engine.last_order();
        } else {
            // What it cuts will not sound, so nobody takes the first sound of this one for its own.
            voice.causes.keep_first_sound(voice.causes.next);
        }
    }
    voice.note_cause_of_order();
    let is_reading = class_kind == ClassAnnouncement::SayAll;
    let order = voice.engine.last_order();
    voice.memory.add(order, phrase, is_reading);
    Ok(())
}

impl SpeechOutput {
    /// The number of the last phrase that the voice took.
    pub(in crate::screen_reader) fn last_order(&self) -> u64 {
        self.engine.last_order()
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

/// Gives the engine time to prepare a phrase that may come next; nothing sounds.
pub(in crate::screen_reader) fn anticipate(voice: &mut SpeechOutput, phrase: &str) {
    if !voice.silence.active() {
        infrastructure_speech::engine_reader::anticipate(&mut voice.engine, phrase);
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
