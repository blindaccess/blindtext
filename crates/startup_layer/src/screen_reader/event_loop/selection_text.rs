//! Announces selection changes of the focused object.

use std::error::Error;
use std::fmt::Write as _;
use std::time::Instant;

use application_layer::selection_watch::{
    LateCursor, Pending, SelectedRanges, SelectionMemory, SelectionNotice, SelectionQuestions,
    Sending,
};
use application_layer::waiting_speech::Scope;
use domain::{ObjectAddress, ObjectId, TextFixed};
use infrastructure_atspi::input_event::ReferenceObject;
use infrastructure_atspi::service::{
    QuerySelectionText, RequestSelectionText, SelectionDocument, StateSelectionText,
};
use messages::selection_text::{
    CurrentSelection, write_fragments, write_selection_change, write_selection_current,
    write_selection_document,
};

use super::{CAPACITY_REFERENCE, ReaderLoop, reverberation::focus_allows_reading};
use crate::screen_reader::stages::Stage;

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
    spoken_text: TextFixed<CAPACITY_FRAGMENT>,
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
            request: RequestSelectionText::new(),
            spoken_text: TextFixed::new(),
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
        if let Some((document_value, hour)) = in_document
            && self.request_selection_document(navigation_target, document_value, hour)
        {
            return;
        }
        if let Some(hour) = in_focus {
            self.announcement.selection.questions.is_told = true;
            self.request_selection_in_focus(hour);
        }
    }

    // The objects of the application whose selection changed in this batch.
    fn selections_of_the_batch(&self) -> impl Iterator<Item = (ReferenceObject<'_>, Instant)> {
        self.verification_batch
            .displayable_with_time()
            .filter(|(input_event, _, _)| {
                input_event.class_kind == "Object"
                    && input_event.value_type == "TextSelectionChanged"
                    && input_event.accessible_object.sender == self.bus.as_str()
            })
            .map(|(input_event, _, hour)| (input_event.accessible_object, hour))
    }

    // Find the last change in a document around the focus, and the last one in the focus itself.
    fn owners_of_selection(
        &self,
        navigation_target: ObjectId,
    ) -> (Option<(ObjectId, Instant)>, Option<Instant>) {
        let service = self.live.service_ref();
        let mirror = service.mirror();
        // The objects of an editor or a page tell what they have selected.
        let reads_objects = service.has_text_of_objects(self.bus.as_str(), self.file_path.as_str());
        let active_state = self
            .announcement
            .selection
            .document_value
            .map(|document_value| document_value.accessible_object);
        let (mut in_document, mut in_focus) = (None, None);
        for (source, hour) in self.selections_of_the_batch() {
            let origin_state = mirror.id_of(source.sender, source.file_path);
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
        focus_allows_reading(
            self.live.service_ref(),
            self.bus.as_str(),
            self.file_path.as_str(),
        )
        .then_some(navigation_target)
    }

    // Send a question. Tells whether its answer will come, also when it has to wait for room.
    fn request_selection(&mut self, search_query: QuerySelectionText, pending: Pending) -> bool {
        let mut path_document = TextFixed::<CAPACITY_REFERENCE>::new();
        let file_path = if let Some(document_value) = pending.document_value {
            let mirror = self.live.service_ref().mirror();
            let Some((bus, file_path)) = mirror.reference(document_value) else {
                return false;
            };
            if bus != self.bus.as_str() || file_path.len() > CAPACITY_REFERENCE {
                return false;
            }
            let _ = path_document.write_str(file_path);
            path_document.as_str()
        } else {
            self.file_path.as_str()
        };
        let accessible_object = ReferenceObject {
            sender: self.bus.as_str(),
            file_path,
        };
        let selection = &mut self.announcement.selection;
        selection.memory.recall_unsaid();
        let sent = self.live.service().start_selection_text(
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

    pub(super) fn advance_selection(&mut self) -> Result<(), Box<dyn Error>> {
        let Some(pending) = self.announcement.selection.questions.pending() else {
            self.repeat_selection_question(Instant::now());
            return Ok(());
        };
        if !self.selection_continues_current(pending) {
            self.discard_selection_text();
            return Ok(());
        }
        let selection = &mut self.announcement.selection;
        let current_status = self
            .live
            .service()
            .advance_selection_text(&mut selection.request, &mut selection.spoken_text)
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
            let mirror = self.live.service_ref().mirror();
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
    ) -> Result<(), Box<dyn Error>> {
        let Some(accessible_object) = pending.document_value else {
            return Ok(());
        };
        let hour = pending.hour;
        let selection = &mut self.announcement.selection;
        let quantity = outcome.quantity();
        let current_item = (quantity > 0).then_some(DocumentCurrent {
            accessible_object,
            selection: outcome,
        });
        let previous = std::mem::replace(&mut selection.document_value, current_item);
        if previous == current_item {
            if current_item.is_none() {
                self.request_selection_in_focus(hour);
            }
            return Ok(());
        }
        selection.reset_range();
        self.say_selection(hour, SelectionNotice::InDocument(quantity))
    }

    // A field selects its text as it takes the focus: that goes after its name.
    fn say_selection(
        &mut self,
        hour: Instant,
        notice: SelectionNotice,
    ) -> Result<(), Box<dyn Error>> {
        self.announcement.selection.questions.is_told = false;
        let delivered_value = self.indicator.nanos_of(hour);
        if self.follows_last_answer(delivered_value) {
            self.write_selection(notice)?;
            // a name that waits for the voice takes the selection with it
            if !self.retry.add_guarded(self.phrase.as_str())
                && !self.add_to_focus()?
                && let Some(focus) = self.focus_current()
            {
                // the name went, and this had no room; it waits while the field is not a password
                self.keep_unsaid_notice(Scope::Echo(focus), self.phrase.clone().as_str());
            }
            return Ok(());
        }
        let filtered = self.indicator.now_ns();
        let (cause, _) = self.open_announcement(delivered_value, filtered, Some(hour))?;
        self.write_selection(notice)?;
        self.indicator.stamp(Stage::FocusResolved, cause);
        self.say_first_part(cause)?;
        self.retry.guard();
        Ok(())
    }

    // Describe the change in the phrase buffer.
    fn write_selection(&mut self, notice: SelectionNotice) -> Result<(), std::fmt::Error> {
        self.phrase.clear();
        let language = self.voice.language();
        match notice {
            SelectionNotice::Change(change_event) => write_selection_change(
                &mut self.phrase,
                change_event,
                self.announcement.selection.spoken_text.as_str(),
                language,
            )?,
            SelectionNotice::Fragments(quantity) => {
                write_fragments(&mut self.phrase, quantity, language)?;
            }
            SelectionNotice::InDocument(quantity) => {
                write_selection_document(&mut self.phrase, quantity, language)?;
            }
            SelectionNotice::Unread => {
                write_selection_current(&mut self.phrase, CurrentSelection::Unavailable, language)?;
            }
        }
        Ok(())
    }

    pub(super) fn discard_selection_text(&mut self) {
        let selection = &mut self.announcement.selection;
        self.live
            .service()
            .cancel_selection_text(&mut selection.request);
        selection.request.forget();
        selection.memory.enter(None);
        selection.questions.leave();
        selection.document_value = None;
        selection.spoken_text.clear();
    }
}
