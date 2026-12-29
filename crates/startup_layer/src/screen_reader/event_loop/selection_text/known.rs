//! The selection that the reader already knows, or that came before its focus.

use std::time::Instant;

use domain::ObjectId;
use infrastructure_atspi::mirror::Mirror;

use super::super::ReaderLoop;
use super::{
    SelectionText,
    document_value::{allows_document, selection_in_editor},
};

impl SelectionText {
    // Take the time of a selection that came before the focus. If it is of the focus, the application
    // has told a change, and an answer without it is not the last one.
    fn take_early(&mut self, mirror: &Mirror, focus: Option<ObjectId>) -> Option<Instant> {
        let (owner, hour) = self.early.take()?;
        self.start_with_focus();
        self.questions.is_told |= owner.zip(focus).is_some_and(|(owner, focus)| {
            let owner = owner.as_reference();
            selection_in_editor(mirror, focus, mirror.id_of(owner.sender, owner.file_path))
        });
        Some(hour)
    }
}

impl ReaderLoop {
    // Ask again when a movement of the cursor may have changed the answer about the selection.
    //
    // Firefox does not always tell that a selection is gone, and the next one would be compared
    // with it. It also tells a new one before the cursor, and answers as before until both came.
    pub(in super::super) fn check_known_selection(&mut self) {
        let focus = self.focus_current();
        let selection = &mut self.announcement.selection;
        let selected = selection.in_batch.take();
        let is_known = selection.memory.is_known(focus);
        let awaits_cursor = selection.cursor.is_awaited() || is_known;
        if selected.is_none() && !awaits_cursor {
            return;
        }
        let moved = self
            .verification_batch
            .displayable_with_time()
            .filter(|(event, _, _)| {
                (event.class_kind, event.value_type) == ("Object", "TextCaretMoved")
                    && event.accessible_object.sender == self.bus.as_str()
            })
            .map(|(_, _, hour)| hour)
            .last();
        if selection.cursor.makes_doubtful(selected, moved, is_known)
            && let Some(hour) = moved
        {
            if selection.memory.awaits_text() {
                selection.questions.ask_later(hour);
            } else {
                self.request_selection_in_focus(hour);
            }
        }
    }

    // Ask for the selection that came before the focus was known.
    pub(in super::super) fn ask_early_selection(&mut self) {
        let focus = self.focus_current();
        let mirror = self.live.service_ref().mirror();
        if let Some(hour) = self.announcement.selection.take_early(mirror, focus) {
            self.request_selection_in_focus(hour);
        }
    }

    // Leave what was selected in another focus. The document around both keeps its own.
    pub(super) fn prepare_selection(&mut self, navigation_target: ObjectId) {
        if self.announcement.selection.memory.object() != Some(navigation_target) {
            let mirror = self.live.service_ref().mirror();
            let document_value =
                self.announcement
                    .selection
                    .document_value
                    .filter(|active_state| {
                        allows_document(mirror, navigation_target, active_state.accessible_object)
                    });
            self.discard_selection_text();
            let memory = &mut self.announcement.selection.memory;
            memory.enter(Some(navigation_target));
            self.announcement.selection.document_value = document_value;
        }
    }

    // A pending range change already describes this movement.
    pub(in super::super) fn changing_selection_in_focus(&self) -> bool {
        let selection = &self.announcement.selection;
        selection.questions.is_open() && selection.memory.is_known(self.focus_current())
    }
}

#[cfg(test)]
mod test_suite {
    use application_layer::selection_watch::Pending;
    use domain::{ObjectAddress, Role};
    use infrastructure_atspi::input_event::ReferenceObject;

    use super::super::super::test_events::mirror_with;
    use super::*;

    // Thunderbird may tell its selection before the reader knows the focus, and answer that there is
    // none for a moment. Nothing else would ask again.
    #[test]
    fn a_selection_before_its_focus_is_insisted_on() {
        const BUS: &str = ":1.7";
        let mirror = mirror_with(BUS, "/body", "", Role::DocumentWeb);
        let focus = mirror.id_of(BUS, "/body");
        for (file_path, is_told) in [("/body", true), ("/other", false)] {
            let mut selection = SelectionText::new();
            let now = Instant::now();
            let owner = ReferenceObject {
                sender: BUS,
                file_path,
            };
            selection.early = Some((ObjectAddress::from_reference(owner), now));
            assert_eq!(selection.take_early(&mirror, focus), Some(now));
            assert!(selection.early.is_none());
            let questions = &mut selection.questions;
            questions.note_unchanged(Pending::in_focus(now), now);
            assert_eq!(questions.deadline().is_some(), is_told, "{file_path}");
        }
    }
}
