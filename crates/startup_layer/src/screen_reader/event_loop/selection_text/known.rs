//! The selection that the reader already knows, or that came before its focus.

use std::time::{Duration, Instant};

use domain::ObjectId;
use infrastructure_atspi::mirror::Mirror;

use super::super::ReaderLoop;
use super::{
    Disambiguation, SelectionText,
    document_value::{allows_document, selection_in_editor},
};

/// How long after its selection the cursor can come. They usually take a tenth of a millisecond.
const LATE_CURSOR: Duration = Duration::from_millis(50);

impl SelectionText {
    // The range that was selected in this object the last time that it was asked.
    pub(in super::super) fn known_range(&self, object: ObjectId) -> Option<domain::RangeText> {
        self.current_state
            .range_extent()
            .filter(|_| self.accessible_object == Some(object))
    }

    // Tell whether the cursor moved after the last question, in a batch without a new selection.
    fn is_doubtful(
        &mut self,
        selected: Option<Instant>,
        moved: Option<Instant>,
        focus: Option<ObjectId>,
    ) -> bool {
        let Some(moved) = moved else {
            self.before_cursor = selected.or(self.before_cursor);
            return false;
        };
        let before = self.before_cursor.take();
        let is_late =
            before.is_some_and(|hour| moved.saturating_duration_since(hour) < LATE_CURSOR);
        selected.is_none() && (is_late || self.is_known(focus))
    }

    // Take the time of a selection that came before the focus. If it is of the focus, the application
    // has told a change, and an answer without it is not the last one.
    fn take_early(&mut self, mirror: &Mirror, focus: Option<ObjectId>) -> Option<Instant> {
        let (owner, hour) = self.early.take()?;
        self.start_with_focus();
        self.is_told |= owner.zip(focus).is_some_and(|(owner, focus)| {
            let owner = owner.reference();
            selection_in_editor(mirror, focus, mirror.id_de(owner.sender, owner.file_path))
        });
        Some(hour)
    }

    // Tell whether the focus had a selection, of one range or more, the last time that it was asked.
    fn is_known(&self, focus: Option<ObjectId>) -> bool {
        focus.is_some()
            && focus == self.accessible_object
            && self.current_state != Disambiguation::NoSelection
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
        let awaits_cursor = selection.before_cursor.is_some() || selection.is_known(focus);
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
        if selection.is_doubtful(selected, moved, focus)
            && let Some(hour) = moved
            && !selection.asks_later(hour)
        {
            self.request_selection_in_focus(hour);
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
        if self.announcement.selection.accessible_object != Some(navigation_target) {
            let mirror = self.live.service_ref().mirror();
            let document_value =
                self.announcement
                    .selection
                    .document_value
                    .filter(|active_state| {
                        allows_document(mirror, navigation_target, active_state.accessible_object)
                    });
            self.discard_selection_text();
            self.announcement.selection.accessible_object = Some(navigation_target);
            self.announcement.selection.document_value = document_value;
        }
    }

    // A pending range change already describes this movement.
    pub(in super::super) fn changing_selection_in_focus(&self) -> bool {
        let selection = &self.announcement.selection;
        (selection.pending.is_some() || selection.again.is_some())
            && selection.current_state != Disambiguation::NoSelection
            && selection.accessible_object.is_some()
            && self.focus_current() == selection.accessible_object
    }
}

#[cfg(test)]
mod test_suite {
    use domain::Role;
    use infrastructure_atspi::input_event::ReferenceObject;

    use super::super::super::{relations::Destination, test_events::mirror_with};
    use super::super::Pending;
    use super::*;

    // Thunderbird may tell its selection before the reader knows the focus, and answer that there is
    // none for a moment. Nothing else would ask again.
    #[test]
    fn a_selection_before_its_focus_is_insisted_on() {
        const BUS: &str = ":1.7";
        let mirror = mirror_with(BUS, "/body", "", Role::DocumentWeb);
        let focus = mirror.id_de(BUS, "/body");
        for (file_path, is_told) in [("/body", true), ("/other", false)] {
            let mut selection = SelectionText::new_instance();
            let now = Instant::now();
            let owner = ReferenceObject {
                sender: BUS,
                file_path,
            };
            selection.early = Some((Destination::desde(owner), now));
            assert_eq!(selection.take_early(&mirror, focus), Some(now));
            assert!(selection.early.is_none());
            selection.note_unchanged(Pending::in_focus(now, 0), now);
            assert_eq!(selection.deadline().is_some(), is_told, "{file_path}");
        }
    }

    // The answer to a selection is only certain once its cursor has moved too.
    #[test]
    fn a_cursor_that_comes_after_its_selection_raises_the_question_again() {
        let mut selection = SelectionText::new_instance();
        let start = Instant::now();
        let after = |micros| Some(start + Duration::from_micros(micros));
        assert!(!selection.is_doubtful(after(0), after(10), None));
        assert!(!selection.is_doubtful(after(1_000), None, None));
        assert!(selection.is_doubtful(None, after(1_150), None));
        assert!(!selection.is_doubtful(None, after(1_200), None));
        // A key pressed much later is another movement.
        assert!(!selection.is_doubtful(after(2_000), None, None));
        assert!(!selection.is_doubtful(None, after(90_000), None));
        // With a known selection every movement may have ended it.
        let object = ObjectId::new_item(3);
        selection.accessible_object = object;
        let range = domain::RangeText::new_item(2, 5, 5).unwrap();
        selection.current_state = Disambiguation::ValueRange(range);
        assert!(selection.is_doubtful(None, after(95_000), object));
        assert!(!selection.is_doubtful(after(96_000), after(96_000), object));
        assert!(!selection.is_doubtful(None, after(97_000), ObjectId::new_item(4)));
        // A selection of several ranges may end with any movement too.
        selection.current_state = Disambiguation::Various(2);
        assert!(selection.is_doubtful(None, after(1_000_000), object));
    }
}
