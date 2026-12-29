//! Asks the application for the letters that it does not tell, because its text already had them.

use std::error::Error;

use application_layer::selection_watch::Sending;
use application_layer::typed_letters::{LetterPlace, LetterPlaces};
use domain::{ChangeText, ObjectAddress, RangeText, ReferenceObject, TextFixed};
use infrastructure_atspi::input_event::AtspiEvent;
use infrastructure_atspi::service::{
    QuerySelectionText, RequestSelectionText, SelectionStartError, StateSelectionText,
};

use super::ConfirmedEcho;
use crate::screen_reader::event_loop::{
    ReaderLoop, reverberation::allows_provider_text, text_cursor::event_in_focus,
};

const LETTER_BYTES: usize = 4;
/// What an event says about the place of a letter that it does not name.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Change {
    /// Text went away after this place.
    Removed(usize),
    Selection,
    /// The cursor stopped after this place.
    Caret(usize),
    Nothing,
}

impl Change {
    fn read(event: &AtspiEvent<'_>) -> Self {
        let offset = usize::try_from(event.data1);
        match (event.class_kind, event.value_type, offset) {
            ("Object", "TextChanged", Ok(start))
                if event.change_text_without_mark_of_system() == Some(ChangeText::Deletion) =>
            {
                Self::Removed(start.saturating_sub(1))
            }
            ("Object", "TextSelectionChanged", _) => Self::Selection,
            ("Object", "TextCaretMoved", Ok(caret)) if caret > 0 => Self::Caret(caret - 1),
            _ => Self::Nothing,
        }
    }
}

/// The places of the letters, and the question about the one that was asked.
pub(super) struct TypedOver {
    pub(super) places: LetterPlaces,
    request: RequestSelectionText,
    letter: TextFixed<LETTER_BYTES>,
}

impl TypedOver {
    pub(super) fn new() -> Self {
        Self {
            places: LetterPlaces::default(),
            request: RequestSelectionText::new(),
            letter: TextFixed::new(),
        }
    }
}

// Tell what became of the question.
fn sending_of(refusal: Option<&SelectionStartError>) -> Sending {
    match refusal {
        None => Sending::Sent,
        Some(refusal) if refusal.lacks_room() => Sending::WithoutRoom,
        Some(_) => Sending::Refused,
    }
}

impl ConfirmedEcho {
    // Tell whether a key without an insertion may have its letter in the place that was noted.
    pub(super) fn waits_for_letter(&self) -> bool {
        self.over.places.are_awaited_by(&self.letters)
    }
}

impl ReaderLoop {
    // Note where a letter may be when the batch took text or selection away from the focus.
    pub(in super::super) fn note_typed_over(&mut self) {
        let mirror = self.live.service_ref().mirror();
        let focus = ReferenceObject {
            sender: self.bus.as_str(),
            file_path: self.file_path.as_str(),
        };
        let selected = mirror
            .id_of(focus.sender, focus.file_path)
            .and_then(|focus| self.announcement.selection.memory.known_range(focus));
        let (mut place, mut caret) = (None, None);
        for (event, _, hour) in self.verification_batch.displayable_with_time() {
            let change = Change::read(&event);
            if change == Change::Nothing || !event_in_focus(mirror, focus, &event) {
                continue;
            }
            let offset = match change {
                Change::Removed(offset) => Some(offset),
                Change::Selection if place.is_none() => {
                    selected.map(domain::RangeText::startup_state)
                }
                Change::Caret(offset) => {
                    caret = Some(offset);
                    None
                }
                _ => None,
            };
            if let Some(offset) = offset {
                place = Some((event.accessible_object, offset, hour));
            }
        }
        if let Some((source, offset, hour)) = place {
            let source = ObjectAddress::from_reference(source);
            let place = source.map(|source| LetterPlace {
                source,
                offset,
                other: caret.filter(|other| *other != offset),
                hour,
            });
            self.writing.confirmed.over.places.note(place);
        }
    }

    // Ask for the letter that may be in the place of a key without an insertion.
    pub(in super::super) fn ask_letter_typed_over(&mut self) {
        if !self.writing.confirmed.waits_for_letter() {
            return;
        }
        let over = &mut self.writing.confirmed.over;
        let Some(place) = over.places.take_pending() else {
            return;
        };
        let service = self.live.service();
        let source = place.source.as_reference();
        let Ok(range) = RangeText::new(place.offset, place.offset + 1, place.offset + 1) else {
            return;
        };
        if allows_provider_text(service.mirror(), source) {
            let query = QuerySelectionText::Content(range);
            let sent = service.start_selection_text(&mut over.request, source, query);
            over.places.follow(place, sending_of(sent.as_ref().err()));
        }
    }

    // Say the key whose letter is there, or look in the other place.
    pub(in super::super) fn advance_letter_typed_over(&mut self) -> Result<(), Box<dyn Error>> {
        let over = &mut self.writing.confirmed.over;
        let Some(place) = over.places.asked().copied() else {
            return Ok(());
        };
        let reply = self
            .live
            .service()
            .advance_selection_text(&mut over.request, &mut over.letter);
        if matches!(reply, Ok(StateSelectionText::InProgress)) {
            return Ok(());
        }
        over.places.close();
        // The field may have become another one since the question, even a password.
        let source = place.source.as_reference();
        if !allows_provider_text(self.live.service_ref().mirror(), source) {
            self.cancel_letter_typed_over();
            return Ok(());
        }
        let over = &mut self.writing.confirmed.over;
        let letter = matches!(reply, Ok(StateSelectionText::Content))
            .then(|| over.letter.as_str().chars().next())
            .flatten();
        let echo = letter.and_then(|letter| {
            self.writing
                .confirmed
                .letters
                .confirm_letter(&place, letter)
        });
        if let Some(echo) = echo {
            self.writing.confirmed.forget_refusal();
            self.say_verified_echo(&echo)?;
            self.writing.confirmed.hold_refused(&echo);
            return Ok(());
        }
        self.writing.confirmed.over.places.look_elsewhere(&place);
        Ok(())
    }

    // Drop the question of the field that is no longer focused.
    pub(in super::super) fn cancel_letter_typed_over(&mut self) {
        let over = &mut self.writing.confirmed.over;
        over.places.note(None);
        if over.places.close() {
            self.live.service().cancel_selection_text(&mut over.request);
        }
    }
}

#[cfg(test)]
mod test_suite {
    use infrastructure_atspi::service::ErrorService;
    use infrastructure_atspi::session::ErrorSession;
    use infrastructure_dbus::EndRequest;

    use super::*;

    // Only a question without room is asked again.
    #[test]
    fn a_question_without_room_is_not_a_refusal() {
        assert_eq!(sending_of(None), Sending::Sent);
        let room = ErrorSession::WithoutResponse(EndRequest::Denied);
        let room = SelectionStartError::from(ErrorService::Session(room));
        assert_eq!(sending_of(Some(&room)), Sending::WithoutRoom);
        let gone = SelectionStartError::from(ErrorService::Omitted);
        assert_eq!(sending_of(Some(&gone)), Sending::Refused);
    }
}
