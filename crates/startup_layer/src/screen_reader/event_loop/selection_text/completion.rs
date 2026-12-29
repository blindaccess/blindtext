//! What changes in the selection when a field autocompletes.

use std::error::Error;
use std::time::Instant;

use super::{Disambiguation, MAXIMUM_CHARACTERS, Pending, disambiguation::typed_through};
use domain::{ChangeSelectionText, ObjectId};
use infrastructure_atspi::service::{QuerySelectionText, SelectionDifference};

use super::super::ReaderLoop;

/// What is said of a change of the selection.
#[derive(Clone, Copy)]
pub(super) enum Notice {
    Change(ChangeSelectionText),
    Fragments(u32),
    DocumentText(u32),
    /// Something was selected, and the application does not give what.
    Unread,
}

impl ReaderLoop {
    // The selection of a deleted text is gone, also when the new one comes in a later batch.
    pub(super) fn forget_replaced_selection(&mut self, focus: Option<ObjectId>) {
        if focus.is_some_and(|focus| self.text_of_focus_replaced(focus)) {
            self.announcement.selection.reset_range();
        }
    }

    // Say whether the batch deleted text of the focus, as a completion does before refilling it.
    fn text_of_focus_replaced(&self, navigation_target: ObjectId) -> bool {
        let mirror = self.live.service_ref().mirror();
        self.verification_batch
            .displayable_with_time()
            .any(|(input_event, _, _)| {
                (input_event.class_kind, input_event.value_type) == ("Object", "TextChanged")
                    && input_event.detail.starts_with("delete")
                    && mirror.id_de(
                        input_event.accessible_object.sender,
                        input_event.accessible_object.file_path,
                    ) == Some(navigation_target)
            })
    }

    // Find what changed since the last selection, and ask for the text that was added.
    pub(super) fn resolve_selection(
        &mut self,
        current_item: Disambiguation,
        pending: Pending,
    ) -> Result<(), Box<dyn Error>> {
        let hour = pending.hour;
        let selection = &mut self.announcement.selection;
        let before = std::mem::replace(&mut selection.current_state, current_item);
        // too many questions took the place of the text of a change, so it is said without it
        let without_text = selection.unsaid.take();
        let mut previous = without_text.unwrap_or(before);
        if selection.request.is_inside() {
            return self.resolve_objects(current_item, pending);
        }
        if previous == current_item {
            selection.settle_change();
            selection.note_unchanged(pending, Instant::now());
            return Ok(());
        }
        if !selection.is_move && typed_through(previous, current_item) {
            // typing over an inline completion: say what it still proposes
            previous = Disambiguation::NoSelection;
        }
        if matches!(previous, Disambiguation::Various(_))
            || matches!(current_item, Disambiguation::Various(_))
        {
            return self.say_selection(hour, Notice::Fragments(current_item.quantity()));
        }
        let change_event =
            ChangeSelectionText::entre(previous.range_extent(), current_item.range_extent());
        selection.spoken_text.clear();
        selection.request.compare_with(previous.range_extent());
        if without_text.is_none()
            && let Some(search_query) = self.text_to_ask(current_item, change_event)
            && self.request_selection(search_query, pending.with_change(change_event))
        {
            self.announcement.selection.unsaid = Some(before);
            return Ok(());
        }
        self.announcement.selection.settle_change();
        self.say_selection(hour, Notice::Change(change_event))
    }

    // A short addition is read. A long one is only counted, but it may have objects to count.
    fn text_to_ask(
        &self,
        current_item: Disambiguation,
        change_event: ChangeSelectionText,
    ) -> Option<QuerySelectionText> {
        let whole = current_item.range_extent()?;
        match change_event.fragment_added {
            Some(asked) if asked.sequence_length() <= MAXIMUM_CHARACTERS => {
                Some(QuerySelectionText::Selected { asked, whole })
            }
            _ => (change_event.addition_items > 0
                && self
                    .live
                    .service_ref()
                    .has_text_of_objects(self.bus.as_str(), self.file_path.as_str()))
            .then_some(QuerySelectionText::Objects(whole)),
        }
    }

    // The objects of the last selection may have changed, although the range of the focus did not.
    fn resolve_objects(
        &mut self,
        current_item: Disambiguation,
        pending: Pending,
    ) -> Result<(), Box<dyn Error>> {
        if let Disambiguation::ValueRange(range) = current_item {
            let pending = pending.with_change(ChangeSelectionText::default());
            if self.request_selection(QuerySelectionText::Objects(range), pending) {
                return Ok(());
            }
        }
        let request = &mut self.announcement.selection.request;
        let total = request.known_total();
        request.forget();
        if current_item == Disambiguation::NoSelection && total == Some(0) {
            // Nothing had been said of a selection whose objects were still empty.
            self.announcement
                .selection
                .note_unchanged(pending, Instant::now());
            return Ok(());
        }
        let notice = match (current_item, total) {
            (Disambiguation::NoSelection, Some(withdrawn)) => Notice::Change(ChangeSelectionText {
                withdrawn,
                ..ChangeSelectionText::default()
            }),
            (Disambiguation::NoSelection, None) => Notice::DocumentText(0),
            (Disambiguation::ValueRange(_), _) => Notice::DocumentText(1),
            (Disambiguation::Various(quantity), _) => Notice::Fragments(quantity),
        };
        self.say_selection(pending.hour, notice)
    }

    // Say what changed. If the selection goes into objects, the answer counted it.
    pub(super) fn say_selection_read(&mut self, pending: Pending) -> Result<(), Box<dyn Error>> {
        let Some(mut change_event) = pending.change_event else {
            return Ok(());
        };
        let selection = &mut self.announcement.selection;
        selection.settle_change();
        if selection.request.difference().is_some() && selection.request.is_short() {
            selection.request.remember();
            return self.say_selection(pending.hour, Notice::DocumentText(1));
        }
        match selection.request.difference() {
            Some(SelectionDifference::Characters { added, withdrawn }) => {
                change_event = ChangeSelectionText {
                    addition_items: added,
                    withdrawn,
                    fragment_added: None,
                };
                if added > MAXIMUM_CHARACTERS {
                    selection.spoken_text.clear();
                }
                selection.request.remember();
            }
            Some(SelectionDifference::TooLong) => {
                selection.request.remember();
                return self.say_selection(pending.hour, Notice::DocumentText(1));
            }
            None => {}
        }
        if change_event.addition_items == 0 && change_event.withdrawn == 0 {
            selection.note_unchanged(pending, Instant::now());
            return Ok(());
        }
        self.say_selection(pending.hour, Notice::Change(change_event))
    }
}
