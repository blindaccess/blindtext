//! Says a text that was copied once the clipboard has it.

use crate::LoopError;
use application_layer::{
    known_objects::text_field::allows_reading,
    marks::Key,
    queries::{QuerySelectionText, SelectionQueries, StateSelectionText},
    session_bus::ClipboardAnswer,
    text_edits::VALIDITY_NS,
};
use domain::{EchoMode, EditionConfirmed, ObjectId, ReferenceObject};
use messages::revision_edit::{EditedText, write_edition};

use super::super::{
    ReaderLoop,
    text_cursor::MASK_CONTROL,
    value_copy::{CopyPending, Phase},
};

impl ReaderLoop {
    pub(in super::super) fn register_copy(&mut self, symbol: u32, current_status: u32) {
        if current_status & MASK_CONTROL == 0 || !matches!(symbol, 0x43 | 0x63) {
            return;
        }
        if self.writing.mode != EchoMode::No {
            self.value_copy.pending = self.prepare_copy();
        }
    }

    fn prepare_copy(&mut self) -> Option<CopyPending> {
        self.coexistence.as_mut()?.session()?;
        let navigation_target = self.focus_for_copy()?;
        let key_button = self.desk.causes.claim_key_of_edition()?;
        Some(CopyPending::new(navigation_target, key_button))
    }

    pub(in super::super) fn cancel_copy(&mut self) {
        if self.value_copy.pending.take().is_none() {
            return;
        }
        let service = self.desk.live.service();
        service.cancel_selection_text(&mut self.value_copy.selection);
        self.value_copy.selected.clear();
        self.cancel_clipboard_copied();
    }

    pub(in super::super) fn advance_copy(&mut self) -> Result<(), LoopError> {
        let Some(pending) = self.copy_current() else {
            return Ok(());
        };
        self.advance_phase_copy(pending)
    }

    fn advance_phase_copy(&mut self, pending: CopyPending) -> Result<(), LoopError> {
        match pending.phase {
            Phase::WaitState => self.wait_change_of_copy(pending),
            Phase::ValueRange => self.advance_range_copied(),
            Phase::Text(range_extent) => self.request_content_copied(range_extent),
            Phase::Disambiguation => self.advance_selection_copied(),
            Phase::Clipboard => return self.advance_clipboard_copied(pending.key_button),
        }
        Ok(())
    }

    fn copy_current(&mut self) -> Option<CopyPending> {
        let pending = self.value_copy.pending?;
        let currently = self.desk.marker.now_ns();
        let duration = currently.saturating_sub(pending.key_button.arrival_ns);
        if duration <= VALIDITY_NS && self.focus_for_copy() == Some(pending.navigation_target) {
            return Some(pending);
        }
        self.cancel_copy();
        None
    }

    fn focus_for_copy(&self) -> Option<ObjectId> {
        let navigation_target = self.focus_current()?;
        let service = self.desk.live.service_ref();
        allows_reading(
            service.mirror(),
            self.desk.bus.as_str(),
            self.desk.path.as_str(),
        )
        .then_some(navigation_target)
    }

    fn wait_change_of_copy(&mut self, pending: CopyPending) {
        let last_item = self.value_copy.last_change;
        if last_item.is_some_and(|hour| hour >= pending.key_button.arrival_ns) {
            self.request_selection_copied(QuerySelectionText::FirstRange, Phase::ValueRange);
        }
    }

    // Ask for something and go to the phase that waits for it. A question without room is asked again
    // in the next turn, while the copy is still recent.
    fn request_selection_copied(&mut self, search_query: QuerySelectionText, next: Phase) {
        let (sender, path) = (self.desk.bus.as_str(), self.desk.path.as_str());
        let accessible_object = ReferenceObject { sender, path };
        let service = self.desk.live.service();
        let request = &mut self.value_copy.selection;
        match service.start_selection_text(request, accessible_object, search_query) {
            Ok(()) => self.value_copy.advance_to(next),
            Err(error) if error.lacks_room() => {}
            Err(_) => self.cancel_copy(),
        }
    }

    fn advance_range_copied(&mut self) {
        match self.collect_selection_copied() {
            Some(StateSelectionText::InProgress) => {}
            Some(StateSelectionText::ValueRange(range_extent)) => {
                self.value_copy.advance_to(Phase::Text(range_extent));
                self.request_content_copied(range_extent);
            }
            _ => self.cancel_copy(),
        }
    }

    fn request_content_copied(&mut self, range_extent: domain::RangeText) {
        let search_query = QuerySelectionText::Selected {
            asked: range_extent,
            whole: range_extent,
        };
        self.request_selection_copied(search_query, Phase::Disambiguation);
    }

    fn advance_selection_copied(&mut self) {
        match self.collect_selection_copied() {
            Some(StateSelectionText::InProgress) => {}
            Some(StateSelectionText::Content) if self.value_copy.is_whole() => {
                self.request_clipboard_copied();
            }
            _ => self.cancel_copy(),
        }
    }

    fn collect_selection_copied(&mut self) -> Option<StateSelectionText> {
        self.desk
            .live
            .service()
            .advance_selection_text(
                &mut self.value_copy.selection,
                &mut self.value_copy.selected,
            )
            .ok()
    }

    fn advance_clipboard_copied(&mut self, key_button: Key) -> Result<(), LoopError> {
        match self.collect_clipboard_copied() {
            ClipboardAnswer::Waiting => return Ok(()),
            ClipboardAnswer::Ready => return self.confirm_copy(key_button),
            ClipboardAnswer::Unavailable => self.cancel_copy(),
        }
        Ok(())
    }

    fn confirm_copy(&mut self, key_button: Key) -> Result<(), LoopError> {
        let Some(spoken_text) = self.value_copy.text_confirmed() else {
            self.cancel_copy();
            return Ok(());
        };
        self.desk.phrase.clear();
        let text = EditedText {
            content: spoken_text,
            shortened: false,
        };
        let language = self.desk.language;
        write_edition(
            &mut self.desk.phrase,
            EditionConfirmed::Duplicate,
            text,
            language,
        )?;
        self.cancel_copy();
        self.say_or_keep_echo(key_button.cause, false, None)
    }
}
