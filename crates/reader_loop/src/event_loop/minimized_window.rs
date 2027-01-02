//! Announces the minimize changes of the window that had focus.

use crate::LoopError;
use application_layer::queries::EventBatch;
use std::fmt::Write as _;

use domain::{ClassAnnouncement, ObjectId, TextFixed, object_current, whole_words};
use messages::{speak_focus::CAPACITY_PHRASE_FOCUS, window_minimization_text};

use super::ReaderLoop;

impl ReaderLoop {
    // Saves the change before updating the batch's focus.
    pub(super) fn note_minimized_window(&mut self) {
        let focused = self.announcement.last_focus.place();
        let focused = focused.map(|focus| focus.window);
        if self.minimized_window.is_idle(focused) {
            return;
        }
        let mirror = self.desk.live.service_ref().mirror();
        for (event, _) in self.events.told() {
            self.minimized_window.observe(&event, mirror, focused);
        }
    }

    // Queues what happened to each window after the new focus.
    pub(super) fn say_minimized_window(&mut self) -> Result<(), LoopError> {
        while let Some((window, minimized)) = self.minimized_window.take() {
            self.say_state_of_window(window, minimized)?;
        }
        Ok(())
    }

    // Queues the state of a window that is still there.
    fn say_state_of_window(&mut self, window: ObjectId, minimized: bool) -> Result<(), LoopError> {
        let mirror = self.desk.live.service_ref().mirror();
        let Some(view) = mirror
            .accessible_object(window)
            .filter(|view| object_current(view.states))
        else {
            return Ok(());
        };
        let state = window_minimization_text(minimized, self.desk.language);
        let phrase = window_phrase(view.as_domain().object_name.unwrap_or_default(), state);
        self.speak_announcement(phrase.as_str(), ClassAnnouncement::AnnouncementPolite)
    }
}

// Put the state after the title, which is cut if both do not fit.
fn window_phrase(title: &str, state: &str) -> TextFixed<CAPACITY_PHRASE_FOCUS> {
    let mut phrase = TextFixed::new();
    let room = CAPACITY_PHRASE_FOCUS.saturating_sub(state.len() + ", ".len());
    let title = if title.len() > room {
        whole_words(&title[..title.floor_char_boundary(room)])
    } else {
        title
    };
    if !title.trim().is_empty() {
        let _ = write!(phrase, "{title}, ");
    }
    let _ = phrase.write_str(state);
    phrase
}

#[cfg(test)]
mod tests {
    use super::*;

    // Whatever the length of the title, the user hears what happened to the window.
    #[test]
    fn a_long_title_leaves_room_for_the_state() {
        for title in ["a".repeat(256), "ñ".repeat(200), "word ".repeat(60)] {
            let phrase = window_phrase(&title, "minimized");
            assert!(phrase.as_str().ends_with(", minimized") && !phrase.trimmed());
        }
        assert_eq!(window_phrase("Mail", "restored").as_str(), "Mail, restored");
        assert_eq!(window_phrase(" ", "restored").as_str(), "restored");
    }
}
