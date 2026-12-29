//! Announces the minimize changes of the window that had focus.

use crate::LoopError;
use application_layer::queries::EventBatch;
use std::fmt::Write as _;

use domain::{
    AccessibleEvent, ClassAnnouncement, Happening, ObjectId, State, TextFixed, WindowChange,
    is_role_window, object_current, whole_words,
};
use messages::{speak_focus::CAPACITY_PHRASE_FOCUS, window_minimization_text};

use super::ReaderLoop;

#[derive(Default)]
pub(super) struct MinimizedWindow {
    previous: Option<ObjectId>,
    pending: Option<(ObjectId, bool)>,
}

impl MinimizedWindow {
    // Remembers the minimized window to recognize its restore.
    fn note(&mut self, focused: Option<ObjectId>, window: ObjectId, minimized: bool) {
        if minimized && focused == Some(window) && self.previous != Some(window) {
            self.previous = Some(window);
            self.pending = Some((window, true));
        } else if !minimized && self.previous == Some(window) {
            self.previous = None;
            self.pending = Some((window, false));
        }
    }
}

impl ReaderLoop {
    // Saves the change before updating the batch's focus.
    pub(super) fn note_minimized_window(&mut self) {
        let focused = self.announcement.last_focus.place();
        let focused = focused.map(|focus| focus.window);
        if focused.is_none() && self.minimized_window.previous.is_none() {
            return;
        }
        let mirror = self.live.service_ref().mirror();
        for (event, _) in self.verification_batch.told() {
            let Some(minimized) = window_change(&event) else {
                continue;
            };
            let source = event.source;
            if let Some(window) = mirror.id_of(source.sender, source.file_path)
                && mirror
                    .accessible_object(window)
                    .is_some_and(|view| is_role_window(view.role))
            {
                self.minimized_window.note(focused, window, minimized);
            }
        }
    }

    // Queues the window state after the new focus.
    pub(super) fn say_minimized_window(&mut self) -> Result<(), LoopError> {
        let Some((window, minimized)) = self.minimized_window.pending.take() else {
            return Ok(());
        };
        let mirror = self.live.service_ref().mirror();
        let Some(view) = mirror
            .accessible_object(window)
            .filter(|view| object_current(view.states))
        else {
            return Ok(());
        };
        let state = window_minimization_text(minimized, self.language);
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

// Accepts both the window signal and the change of the iconified bit.
fn window_change(event: &AccessibleEvent<'_>) -> Option<bool> {
    match event.what {
        Happening::Window(WindowChange::Minimized, _) => Some(true),
        Happening::Window(WindowChange::Restored, _) => Some(false),
        Happening::State {
            state: State::Minimized,
            is_on,
        } => Some(is_on),
        _ => None,
    }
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
