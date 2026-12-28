//! A letter typed over a text that already had it.
//!
//! An application compares its text before and after each key. When a letter replaces a selection
//! that begins or ends with it, the application only tells that the rest went away. An address bar
//! writes like that over the address that it proposes, so the letter is read in its place.

use std::error::Error;
use std::time::{Duration, Instant};

use domain::{RangeText, TextFixed};
use infrastructure_atspi::input_event::{AtspiEvent, ChangeText, ReferenceObject};
use infrastructure_atspi::service::{
    QuerySelectionText, RequestSelectionText, SelectionStartError, StateSelectionText,
};

use super::{EchoConfirmed, EchoVerified, KeyEcho, VALIDITY};
use crate::screen_reader::event_loop::{
    ReaderLoop, relations::Destination, reverberation::allows_provider_text,
    text_cursor::event_in_focus,
};

const LETTER_BYTES: usize = 4;
/// How long before its key a change may arrive, because they come through different connections.
const AHEAD_OF_KEY: Duration = Duration::from_millis(100);

/// Where the letter of a key may be, although nothing told that it was inserted.
#[derive(Clone, Copy)]
struct Place {
    source: Destination,
    offset: usize,
    /// Another place to look, if the letter is not in the first one.
    other: Option<usize>,
    hour: Instant,
}

impl Place {
    // Tell whether this key may be the one that changed the text.
    fn fits(&self, key: &KeyEcho) -> bool {
        key.hour <= self.hour + AHEAD_OF_KEY
            && self.hour.saturating_duration_since(key.hour) <= VALIDITY
    }
}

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

pub(super) struct TypedOver {
    pending: Option<Place>,
    asked: Option<Place>,
    request: RequestSelectionText,
    letter: TextFixed<LETTER_BYTES>,
}

impl TypedOver {
    pub(super) fn new_item() -> Self {
        Self {
            pending: None,
            asked: None,
            request: RequestSelectionText::new_item(),
            letter: TextFixed::new_item(),
        }
    }

    // Keep the place that was asked, or leave it for the next turn if the question had no room. It
    // ends when the key is too old.
    fn follow(&mut self, place: &Place, refusal: Option<&SelectionStartError>) {
        match refusal {
            None => self.asked = Some(*place),
            Some(refusal) if refusal.lacks_room() => self.pending = Some(*place),
            Some(_) => {}
        }
    }

    // The keys that waited have their insertion, or belonged to another field.
    pub(super) fn forget(&mut self) {
        self.pending = None;
    }
}

impl EchoConfirmed {
    // Tell whether a key without an insertion may have its letter in the place that was noted.
    pub(in super::super) fn waits_for_letter(&self) -> bool {
        self.over
            .pending
            .as_ref()
            .is_some_and(|place| self.keycaps.iter().any(|key| place.fits(key)))
    }

    // Confirm the last key that wrote this letter, and forget the ones before it.
    fn confirm_letter(&mut self, place: &Place, letter: char) -> Option<EchoVerified> {
        let index = self.keycaps.iter().rposition(|key| {
            place.fits(key) && (letter == key.character || Some(letter) == key.composed)
        })?;
        self.keys_discarded += u32::try_from(index).unwrap_or_default();
        drop(self.keycaps.drain(..index));
        let key = self.keycaps.pop_front()?;
        Some(EchoVerified {
            character: letter,
            cause: key.cause,
            hour: place.hour,
            item_position: i32::try_from(place.offset).ok()?,
            source: place.source,
        })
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
            .id_de(focus.sender, focus.file_path)
            .and_then(|focus| self.announcement.selection.known_range(focus));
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
            self.confirmed_echo.over.pending = Destination::desde(source).map(|source| Place {
                source,
                offset,
                other: caret.filter(|other| *other != offset),
                hour,
            });
        }
    }

    // Ask for the letter that may be in the place of a key without an insertion.
    pub(in super::super) fn ask_letter_typed_over(&mut self) {
        if !self.confirmed_echo.waits_for_letter() {
            return;
        }
        let over = &mut self.confirmed_echo.over;
        let Some(place) = over.pending.take() else {
            return;
        };
        let service = self.live.service();
        let source = place.source.reference();
        let Ok(range) = RangeText::new_item(place.offset, place.offset + 1, place.offset + 1)
        else {
            return;
        };
        if allows_provider_text(service.mirror(), source) {
            let query = QuerySelectionText::Content(range);
            let sent = service.start_selection_text(&mut over.request, source, query);
            over.follow(&place, sent.as_ref().err());
        }
    }

    // Say the key whose letter is there, or look in the other place.
    pub(in super::super) fn advance_letter_typed_over(&mut self) -> Result<(), Box<dyn Error>> {
        let over = &mut self.confirmed_echo.over;
        let Some(place) = over.asked else {
            return Ok(());
        };
        let reply = self
            .live
            .service()
            .advance_selection_text(&mut over.request, &mut over.letter);
        if matches!(reply, Ok(StateSelectionText::InProgress)) {
            return Ok(());
        }
        over.asked = None;
        // The field may have become another one since the question, even a password.
        let source = place.source.reference();
        if !allows_provider_text(self.live.service_ref().mirror(), source) {
            self.cancel_letter_typed_over();
            return Ok(());
        }
        let over = &mut self.confirmed_echo.over;
        let letter = matches!(reply, Ok(StateSelectionText::Content))
            .then(|| over.letter.as_str().chars().next())
            .flatten();
        let echo = letter.and_then(|letter| self.confirmed_echo.confirm_letter(&place, letter));
        if let Some(echo) = echo {
            self.confirmed_echo.forget_refusal();
            self.say_verified_echo(&echo)?;
            self.confirmed_echo.hold_refused(echo);
            return Ok(());
        }
        let over = &mut self.confirmed_echo.over;
        if let Some(offset) = place.other.filter(|_| over.pending.is_none()) {
            over.pending = Some(Place {
                offset,
                other: None,
                ..place
            });
        }
        Ok(())
    }

    // Drop the question of the field that is no longer focused.
    pub(in super::super) fn cancel_letter_typed_over(&mut self) {
        let over = &mut self.confirmed_echo.over;
        over.forget();
        if over.asked.take().is_some() {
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

    fn place(hour: Instant) -> Place {
        Place {
            source: Destination::new_item(),
            offset: 3,
            other: None,
            hour,
        }
    }

    // The letter that stayed confirms its key, and an older key is left out.
    #[test]
    fn the_letter_in_its_place_confirms_the_last_key_that_wrote_it() {
        let now = Instant::now();
        let mut echo = EchoConfirmed::new_item();
        echo.save_key('x', 1, now, None);
        echo.save_key('p', 2, now, None);
        assert!(echo.confirm_letter(&place(now), 'a').is_none());
        let verified = echo.confirm_letter(&place(now), 'p').unwrap();
        assert_eq!(
            (verified.character, verified.cause, verified.item_position),
            ('p', 2, 3)
        );
        assert!(echo.confirm_letter(&place(now), 'x').is_none());
        assert_eq!(echo.take_discarded(), (1, 0));
    }

    // A change does not answer a key that was pressed later, or one that is too old.
    #[test]
    fn only_a_key_of_that_moment_waits_for_the_letter() {
        let now = Instant::now();
        for (hour, waits) in [
            (now, true),
            (now + Duration::from_millis(50), true),
            (now + Duration::from_millis(300), false),
        ] {
            let mut echo = EchoConfirmed::new_item();
            echo.over.pending = Some(place(now));
            assert!(!echo.waits_for_letter());
            echo.save_key('p', 1, hour, None);
            assert_eq!(echo.waits_for_letter(), waits);
        }
        let mut echo = EchoConfirmed::new_item();
        echo.save_key('p', 1, now, None);
        echo.over.pending = Some(place(now + VALIDITY + Duration::from_millis(1)));
        assert!(!echo.waits_for_letter());
    }

    // Nothing else would tell the place again if the only question did not fit.
    #[test]
    fn a_letter_without_room_is_asked_again() {
        let now = Instant::now();
        let mut echo = EchoConfirmed::new_item();
        echo.save_key('p', 1, now, None);
        let room = ErrorSession::WithoutResponse(EndRequest::Denied);
        let room = SelectionStartError::from(ErrorService::Session(room));
        echo.over.follow(&place(now), Some(&room));
        assert!(echo.waits_for_letter() && echo.over.asked.is_none());
        let again = echo.over.pending.take().unwrap();
        echo.over.follow(&again, None);
        assert!(!echo.waits_for_letter() && echo.over.asked.is_some());
        let gone = SelectionStartError::from(ErrorService::Omitted);
        echo.over.follow(&place(now), Some(&gone));
        assert!(!echo.waits_for_letter());
    }

    // A key with its own insertion needs no question.
    #[test]
    fn an_insertion_leaves_nothing_to_ask() {
        let now = Instant::now();
        let mut echo = EchoConfirmed::new_item();
        echo.over.pending = Some(place(now));
        echo.save_key('p', 1, now, None);
        echo.save_insertion(super::super::Insertion {
            hour: now,
            character: Some('p'),
            item_position: 0,
            beginning_replacement_ns: None,
        });
        assert!(echo.record(now).is_some());
        echo.save_key('q', 2, now, None);
        assert!(!echo.waits_for_letter());
    }
}
