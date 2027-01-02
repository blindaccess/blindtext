//! Announces selection changes of the focused object.

use crate::LoopError;
use std::fmt::Write as _;
use std::time::Instant;

use crate::applications::RequestSelectionText;
use application_layer::{
    known_objects::text_field::allows_reading,
    marks::Stage,
    pending_phrase::PendingPart,
    queries::{
        AskedSelection, EventBatch, QuerySelectionText, SelectionDocument, SelectionQueries,
        StateSelectionText,
    },
    selection_watch::{
        LateCursor, Pending, SelectedRanges, SelectionMemory, SelectionNotice, SelectionQuestions,
        Sending,
    },
    waiting_speech::Scope,
};
use domain::{Happening, ObjectAddress, ObjectId, ReferenceObject, TextFixed};
use messages::selection_text::{
    CurrentSelection, write_fragments, write_selection_change, write_selection_current,
    write_selection_document,
};

use super::{CAPACITY_REFERENCE, ReaderLoop};

mod completion;
mod document_value;
mod known;
mod pending;
use document_value::{allows_document, document_of_event, selection_in_editor};

const MAXIMUM_CHARACTERS: usize = 64;
const CAPACITY_FRAGMENT: usize = MAXIMUM_CHARACTERS * 4;

#[derive(Clone, Copy, PartialEq, Eq)]
struct DocumentCurrent {
    accessible_object: ObjectId,
    selection: SelectionDocument,
}

/// What the reader knows of the selection, with the request that asks for it.
pub(super) struct SelectionText {
    pub(super) memory: SelectionMemory,
    pub(super) questions: SelectionQuestions,
    cursor: LateCursor,
    document_value: Option<DocumentCurrent>,
    /// The focus has just been announced, so its selection is new for the user.
    new_focus: bool,
    /// A selection that came before the mirror knew the focus.
    early: Option<(Option<ObjectAddress>, Instant)>,
    /// A selection that this batch brought.
    in_batch: Option<Instant>,
    request: RequestSelectionText,
    text: TextFixed<CAPACITY_FRAGMENT>,
}

impl SelectionText {
    // Forget what was selected when the selection loses its context.
    fn reset_range(&mut self) {
        self.request.forget();
        self.memory.forget();
    }

    pub(super) fn new() -> Self {
        Self {
            memory: SelectionMemory::default(),
            questions: SelectionQuestions::default(),
            cursor: LateCursor::default(),
            document_value: None,
            new_focus: false,
            early: None,
            in_batch: None,
            request: RequestSelectionText::default(),
            text: TextFixed::new(),
        }
    }

    // Note whether a key may change the selection by moving its end: arrows, Home, End and pages.
    pub(super) const fn note_key(&mut self, symbol: u32) {
        self.memory.is_move = matches!(symbol, 0xFF50..=0xFF57 | 0xFF95..=0xFF9C);
    }

    // Take the selection that comes with a new focus as one that was never said.
    pub(super) fn meet_focus(&mut self) {
        self.new_focus = true;
        self.early = None;
    }

    // Forget the range of an earlier visit when the first selection of a new focus comes.
    fn start_with_focus(&mut self) {
        if std::mem::take(&mut self.new_focus) {
            self.reset_range();
        }
    }
}

impl ReaderLoop {
    // Ask what is selected when the batch says that it changed.
    pub(super) fn handle_selection_of_the_batch(&mut self) {
        let focus = self.focus_current();
        self.forget_replaced_selection(focus);
        let Some((_, hour)) = self.selections_of_the_batch().next() else {
            return;
        };
        self.announcement.selection.in_batch = Some(hour);
        let Some(navigation_target) = focus else {
            let last = self.selections_of_the_batch().last();
            let last = last.map(|(owner, hour)| (ObjectAddress::from_reference(owner), hour));
            self.announcement.selection.early = last;
            return;
        };
        self.announcement.selection.start_with_focus();
        let (in_document, in_focus) = self.owners_of_selection(navigation_target);
        if let Some((document_value, hour)) = in_document {
            self.announcement.selection.questions.is_told = true;
            if self.request_selection_document(navigation_target, document_value, hour) {
                return;
            }
            // the focus may have nothing to read, so the document is asked again
            if in_focus.is_none() {
                let question = Pending::in_document(hour, document_value);
                let questions = &mut self.announcement.selection.questions;
                questions.fail(question, Instant::now());
            }
        }
        if let Some(hour) = in_focus {
            self.announcement.selection.questions.is_told = true;
            // a refusal counts as an answer that did not come, so it is asked again
            if !self.request_selection_in_focus(hour) && self.focus_for_selection().is_some() {
                let questions = &mut self.announcement.selection.questions;
                questions.fail(Pending::in_focus(hour), Instant::now());
            }
        }
    }

    // The objects of the application whose selection changed in this batch.
    fn selections_of_the_batch(&self) -> impl Iterator<Item = (ReferenceObject<'_>, Instant)> {
        self.events
            .told()
            .filter(|(event, _)| {
                event.what == Happening::TextSelection
                    && event.source.sender == self.desk.bus.as_str()
            })
            .map(|(event, hour)| (event.source, hour))
    }

    // Find the last change in a document around the focus, and the last one in the focus itself.
    fn owners_of_selection(
        &self,
        navigation_target: ObjectId,
    ) -> (Option<(ObjectId, Instant)>, Option<Instant>) {
        let service = self.desk.live.service_ref();
        let mirror = service.mirror();
        // The objects of an editor or a page tell what they have selected.
        let reads_objects =
            service.has_text_of_objects(self.desk.bus.as_str(), self.desk.path.as_str());
        let active_state = self
            .announcement
            .selection
            .document_value
            .map(|document_value| document_value.accessible_object);
        let (mut in_document, mut in_focus) = (None, None);
        for (source, hour) in self.selections_of_the_batch() {
            let origin_state = mirror.id_of(source.sender, source.path);
            let document_value =
                document_of_event(mirror, navigation_target, origin_state, active_state);
            match document_value {
                Some(document_value) if !reads_objects => {
                    in_document = Some((document_value, hour));
                }
                None if !selection_in_editor(mirror, navigation_target, origin_state) => {}
                _ => in_focus = Some(hour),
            }
        }
        (in_document, in_focus)
    }

    fn request_selection_document(
        &mut self,
        navigation_target: ObjectId,
        document_value: ObjectId,
        hour: Instant,
    ) -> bool {
        self.prepare_selection(navigation_target);
        self.request_selection(
            QuerySelectionText::DocumentText,
            Pending::in_document(hour, document_value),
        )
    }

    pub(super) fn request_selection_in_focus(&mut self, hour: Instant) -> bool {
        let selection = &self.announcement.selection;
        let pending = selection.questions.pending();
        if pending.is_some_and(|request| request.document_value.is_some())
            && self.focus_current() == selection.memory.object()
        {
            return true;
        }
        let Some(navigation_target) = self.focus_for_selection() else {
            return false;
        };
        self.prepare_selection(navigation_target);
        self.request_selection(QuerySelectionText::Quantity, Pending::in_focus(hour))
    }

    pub(super) fn focus_for_selection(&self) -> Option<ObjectId> {
        let navigation_target = self.focus_current()?;
        allows_reading(
            self.desk.live.service_ref().mirror(),
            self.desk.bus.as_str(),
            self.desk.path.as_str(),
        )
        .then_some(navigation_target)
    }

    // Send a question. Tells whether its answer will come, also when it has to wait for room.
    fn request_selection(&mut self, search_query: QuerySelectionText, pending: Pending) -> bool {
        let mut path_document = TextFixed::<CAPACITY_REFERENCE>::new();
        let path = if let Some(document_value) = pending.document_value {
            let mirror = self.desk.live.service_ref().mirror();
            let Some((bus, path)) = mirror.reference(document_value) else {
                return false;
            };
            if bus != self.desk.bus.as_str() || path.len() > CAPACITY_REFERENCE {
                return false;
            }
            let _ = path_document.write_str(path);
            path_document.as_str()
        } else {
            self.desk.path.as_str()
        };
        let accessible_object = ReferenceObject {
            sender: self.desk.bus.as_str(),
            path,
        };
        let selection = &mut self.announcement.selection;
        selection.memory.recall_unsaid();
        let sent = self.desk.live.service().start_selection_text(
            &mut selection.request,
            accessible_object,
            search_query,
        );
        let sending = match sent {
            Ok(()) => Sending::Sent,
            Err(refusal) if refusal.lacks_room() => Sending::WithoutRoom,
            Err(_) => Sending::Refused,
        };
        selection.questions.follow(pending, sending, Instant::now())
    }

    pub(super) fn advance_selection(&mut self) -> Result<(), LoopError> {
        let Some(pending) = self.announcement.selection.questions.pending() else {
            return self.repeat_selection_question(Instant::now());
        };
        if !self.selection_continues_current(pending) {
            self.discard_selection_text();
            return Ok(());
        }
        let selection = &mut self.announcement.selection;
        let current_status = self
            .desk
            .live
            .service()
            .advance_selection_text(&mut selection.request, &mut selection.text)
            .unwrap_or(StateSelectionText::Unsuccessful);
        if matches!(current_status, StateSelectionText::InProgress) {
            return Ok(());
        }
        selection.questions.close();
        match current_status {
            StateSelectionText::DocumentText(outcome) => {
                self.resolve_selection_document(pending, outcome)
            }
            StateSelectionText::Quantity(0) => {
                self.resolve_selection(SelectedRanges::Nothing, pending)
            }
            StateSelectionText::Quantity(1) => self.request_first_range(pending),
            StateSelectionText::Quantity(quantity) => {
                self.resolve_selection(SelectedRanges::Several(quantity), pending)
            }
            StateSelectionText::ValueRange(range_extent) => {
                self.resolve_selection(SelectedRanges::One(range_extent), pending)
            }
            StateSelectionText::Content => self.say_selection_read(pending),
            StateSelectionText::Unsuccessful => self.failure_selection(pending),
            StateSelectionText::InProgress => Ok(()),
        }
    }

    fn selection_continues_current(&self, pending: Pending) -> bool {
        if let Some(document_value) = pending.document_value {
            let mirror = self.desk.live.service_ref().mirror();
            return self.focus_current().is_some_and(|navigation_target| {
                self.announcement.selection.memory.object() == Some(navigation_target)
                    && allows_document(mirror, navigation_target, document_value)
            });
        }
        self.focus_for_selection() == self.announcement.selection.memory.object()
    }

    fn resolve_selection_document(
        &mut self,
        pending: Pending,
        outcome: SelectionDocument,
    ) -> Result<(), LoopError> {
        let Some(accessible_object) = pending.document_value else {
            return Ok(());
        };
        let hour = pending.hour;
        let selection = &mut self.announcement.selection;
        let quantity = outcome.quantity();
        let current = (quantity > 0).then_some(DocumentCurrent {
            accessible_object,
            selection: outcome,
        });
        selection.questions.is_told = false;
        let previous = std::mem::replace(&mut selection.document_value, current);
        if previous == current {
            if current.is_none() {
                self.request_selection_in_focus(hour);
            }
            return Ok(());
        }
        selection.reset_range();
        self.say_selection(hour, SelectionNotice::InDocument(quantity))
    }

    // A field selects its text as it takes the focus: that goes after its name.
    fn say_selection(&mut self, hour: Instant, notice: SelectionNotice) -> Result<(), LoopError> {
        self.announcement.selection.questions.is_told = false;
        let delivered_value = self.desk.marker.nanos_of(hour);
        if self.follows_last_answer(delivered_value) {
            self.write_selection(notice)?;
            // a name that waits for the voice takes the selection with it
            if !self.retry.parts.add_guarded(self.desk.phrase.as_str())
                && !self.add_to_focus()?
                && let Some(focus) = self.focus_current()
            {
                // the name went, and this had no room; it waits while the field is not a password
                self.keep_unsaid_notice(Scope::Echo(focus), self.desk.phrase.clone().as_str());
            }
            return Ok(());
        }
        let filtered = self.desk.marker.now_ns();
        let (cause, _) = self.open_announcement(delivered_value, filtered, Some(hour))?;
        self.write_selection(notice)?;
        self.desk.marker.stamp(Stage::FocusResolved, cause);
        self.say_first_part(cause)?;
        self.retry.parts.mark(PendingPart::Content);
        Ok(())
    }

    // Describe the change in the phrase buffer.
    fn write_selection(&mut self, notice: SelectionNotice) -> Result<(), std::fmt::Error> {
        self.desk.phrase.clear();
        let language = self.desk.language;
        match notice {
            SelectionNotice::Change(change_event) => write_selection_change(
                &mut self.desk.phrase,
                change_event,
                self.announcement.selection.text.as_str(),
                language,
            )?,
            SelectionNotice::Fragments(quantity) => {
                write_fragments(&mut self.desk.phrase, quantity, language)?;
            }
            SelectionNotice::InDocument(quantity) => {
                write_selection_document(&mut self.desk.phrase, quantity, language)?;
            }
            SelectionNotice::Unread => {
                write_selection_current(
                    &mut self.desk.phrase,
                    CurrentSelection::Unavailable,
                    language,
                )?;
            }
        }
        Ok(())
    }

    pub(super) fn discard_selection_text(&mut self) {
        let selection = &mut self.announcement.selection;
        self.desk
            .live
            .service()
            .cancel_selection_text(&mut selection.request);
        selection.request.forget();
        selection.memory.enter(None);
        selection.questions.leave();
        selection.document_value = None;
        selection.text.clear();
    }
}
