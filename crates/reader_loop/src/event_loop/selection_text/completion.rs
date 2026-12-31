//! What changes in the selection when a field autocompletes.

use crate::LoopError;
use std::time::Instant;

use application_layer::{
    queries::{
        AskedSelection, EventBatch, QuerySelectionText, SelectionDifference, SelectionQueries,
    },
    selection_watch::{Pending, SelectedRanges, SelectionChange, SelectionNotice},
};
use domain::{ChangeSelectionText, ChangeText, ObjectId};

use super::super::ReaderLoop;
use super::MAXIMUM_CHARACTERS;

impl ReaderLoop {
    // The selection of a deleted text is gone, also when the new one comes in a later batch.
    pub(super) fn forget_replaced_selection(&mut self, focus: Option<ObjectId>) {
        if focus.is_some_and(|focus| self.text_of_focus_replaced(focus)) {
            let pending = self.announcement.selection.questions.pending();
            self.announcement.selection.reset_range();
            // the answer on its way may be about the text that is gone
            if let Some(pending) = pending {
                self.discard_selection_text();
                self.request_selection_in_focus(pending.hour);
            }
        }
    }

    // Say whether the batch deleted text of the focus, as a completion does before refilling it.
    fn text_of_focus_replaced(&self, navigation_target: ObjectId) -> bool {
        let mirror = self.desk.live.service_ref().mirror();
        self.events.told().any(|(event, _)| {
            event.change_of_text() == Some(ChangeText::Deletion)
                && mirror.id_of(event.source.sender, event.source.path) == Some(navigation_target)
        })
    }

    // Find what changed since the last selection, and ask for the text that was added.
    pub(super) fn resolve_selection(
        &mut self,
        current_item: SelectedRanges,
        pending: Pending,
    ) -> Result<(), LoopError> {
        let hour = pending.hour;
        let selection = &mut self.announcement.selection;
        let is_inside = selection.request.is_inside();
        let (change, previous, before) = match selection.memory.receive(current_item, is_inside) {
            SelectionChange::InObjects => return self.resolve_objects(current_item, pending),
            SelectionChange::Same => {
                selection.questions.note_unchanged(pending, Instant::now());
                return Ok(());
            }
            SelectionChange::Several(quantity) => {
                return self.say_selection(hour, SelectionNotice::Fragments(quantity));
            }
            SelectionChange::Range {
                change,
                previous,
                before,
            } => (change, previous, before),
        };
        selection.spoken_text.clear();
        selection.request.compare_with(previous);
        if let Some(before) = before
            && let Some(search_query) = self.text_to_ask(current_item, change)
            && self.request_selection(search_query, pending.with_change(change))
        {
            self.announcement.selection.memory.await_text(before);
            return Ok(());
        }
        self.announcement.selection.memory.settle();
        self.say_selection(hour, SelectionNotice::Change(change))
    }

    // A short addition is read. A long one is only counted, but it may have objects to count.
    fn text_to_ask(
        &self,
        current_item: SelectedRanges,
        change_event: ChangeSelectionText,
    ) -> Option<QuerySelectionText> {
        let whole = current_item.range()?;
        match change_event.fragment_added {
            Some(asked) if asked.sequence_length() <= MAXIMUM_CHARACTERS => {
                Some(QuerySelectionText::Selected { asked, whole })
            }
            _ => (change_event.addition_items > 0
                && self
                    .desk
                    .live
                    .service_ref()
                    .has_text_of_objects(self.desk.bus.as_str(), self.desk.path.as_str()))
            .then_some(QuerySelectionText::Objects(whole)),
        }
    }

    // The objects of the last selection may have changed, although the range of the focus did not.
    fn resolve_objects(
        &mut self,
        current_item: SelectedRanges,
        pending: Pending,
    ) -> Result<(), LoopError> {
        if let SelectedRanges::One(range) = current_item {
            let pending = pending.with_change(ChangeSelectionText::default());
            if self.request_selection(QuerySelectionText::Objects(range), pending) {
                return Ok(());
            }
        }
        let request = &mut self.announcement.selection.request;
        let total = request.known_total();
        request.forget();
        let Some(notice) = SelectionNotice::of_objects(current_item, total) else {
            let questions = &mut self.announcement.selection.questions;
            questions.note_unchanged(pending, Instant::now());
            return Ok(());
        };
        self.say_selection(pending.hour, notice)
    }

    // Say what changed. If the selection goes into objects, the answer counted it.
    pub(super) fn say_selection_read(&mut self, pending: Pending) -> Result<(), LoopError> {
        let Some(mut change_event) = pending.change_event else {
            return Ok(());
        };
        let selection = &mut self.announcement.selection;
        selection.memory.settle();
        if selection.request.difference().is_some() && selection.request.is_short() {
            selection.request.remember();
            return self.say_selection(pending.hour, SelectionNotice::InDocument(1));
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
                return self.say_selection(pending.hour, SelectionNotice::InDocument(1));
            }
            None => {}
        }
        if change_event.addition_items == 0 && change_event.withdrawn == 0 {
            selection.questions.note_unchanged(pending, Instant::now());
            return Ok(());
        }
        self.say_selection(pending.hour, SelectionNotice::Change(change_event))
    }
}
