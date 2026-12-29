//! A letter typed over a text that already had it.
//!
//! An application compares its text before and after each key. When a letter replaces a selection
//! that begins or ends with it, the application only tells that the rest went away. An address bar
//! writes like that over the address that it proposes, so the letter is read in its place.

use std::time::{Duration, Instant};

use domain::ObjectAddress;

use super::{PendingLetters, TypedKey, VALIDITY};
use crate::selection_watch::Sending;

/// How long before its key a change may arrive, because they come through different connections.
const AHEAD_OF_KEY: Duration = Duration::from_millis(100);

/// Where the letter of a key may be, although nothing told that it was inserted.
#[derive(Clone, Copy, Debug)]
pub struct LetterPlace {
    pub source: ObjectAddress,
    pub offset: usize,
    /// Another place to look, if the letter is not in the first one.
    pub other: Option<usize>,
    pub hour: Instant,
}

impl LetterPlace {
    // Tell whether this key may be the one that changed the text.
    pub(super) fn fits(&self, key: &TypedKey) -> bool {
        key.hour <= self.hour + AHEAD_OF_KEY
            && self.hour.saturating_duration_since(key.hour) <= VALIDITY
    }
}

/// The place that has to be asked, and the one that was asked.
#[derive(Debug, Default)]
pub struct LetterPlaces {
    pending: Option<LetterPlace>,
    asked: Option<LetterPlace>,
}

impl LetterPlaces {
    /// Notes where a letter may be, or that the last change does not tell it.
    pub const fn note(&mut self, place: Option<LetterPlace>) {
        self.pending = place;
    }

    /// Tells whether the place that was noted may have the letter of a key that waits.
    #[must_use]
    pub fn are_awaited_by(&self, letters: &PendingLetters) -> bool {
        let place = self.pending.as_ref();
        place.is_some_and(|place| letters.waits_at(place))
    }

    /// Takes the place that has to be asked.
    pub const fn take_pending(&mut self) -> Option<LetterPlace> {
        self.pending.take()
    }

    /// Keeps the place that was asked, or leaves it for the next turn if the question had no room. It
    /// ends when the key is too old.
    pub const fn follow(&mut self, place: LetterPlace, sending: Sending) {
        match sending {
            Sending::Sent => self.asked = Some(place),
            Sending::WithoutRoom => self.pending = Some(place),
            Sending::Refused => {}
        }
    }

    /// The place that was asked.
    #[must_use]
    pub const fn asked(&self) -> Option<&LetterPlace> {
        self.asked.as_ref()
    }

    /// Leaves the question, and tells whether there was one.
    pub const fn close(&mut self) -> bool {
        self.asked.take().is_some()
    }

    /// The letter was not there: leaves the other place to be asked, unless a later change told one.
    pub fn look_elsewhere(&mut self, place: &LetterPlace) {
        if let Some(offset) = place.other.filter(|_| self.pending.is_none()) {
            self.pending = Some(LetterPlace {
                offset,
                other: None,
                ..*place
            });
        }
    }
}

#[cfg(test)]
mod test_suite {
    use domain::ReferenceObject;

    use super::super::pending::typed;
    use super::*;

    fn place(hour: Instant) -> LetterPlace {
        let source = ReferenceObject {
            sender: ":1.7",
            file_path: "/field",
        };
        LetterPlace {
            source: ObjectAddress::from_reference(source).unwrap(),
            offset: 3,
            other: None,
            hour,
        }
    }

    // The letter that stayed confirms its key, and an older key is left out.
    #[test]
    fn the_letter_in_its_place_confirms_the_last_key_that_wrote_it() {
        let now = Instant::now();
        let mut letters = PendingLetters::default();
        letters.save_key(typed('x', 1, now));
        letters.save_key(typed('p', 2, now));
        assert!(letters.confirm_letter(&place(now), 'a').is_none());
        let found = letters.confirm_letter(&place(now), 'p').unwrap();
        assert_eq!((found.character, found.cause, found.place), ('p', 2, 3));
        assert!(letters.confirm_letter(&place(now), 'x').is_none());
        assert_eq!((letters.lost.keys, letters.lost.insertions), (1, 0));
    }

    // A change does not answer a key that was pressed later, or one that is too old.
    #[test]
    fn only_a_key_of_that_moment_waits_for_the_letter() {
        let now = Instant::now();
        let after = |milliseconds| now + Duration::from_millis(milliseconds);
        for (pressed, changed, waits) in [
            (now, now, true),
            (after(50), now, true),
            (after(300), now, false),
            (now, now + VALIDITY + Duration::from_millis(1), false),
        ] {
            let mut letters = PendingLetters::default();
            let mut places = LetterPlaces::default();
            letters.save_key(typed('p', 1, pressed));
            assert!(!places.are_awaited_by(&letters));
            places.note(Some(place(changed)));
            assert_eq!(places.are_awaited_by(&letters), waits);
            assert!(!places.are_awaited_by(&PendingLetters::default()));
        }
    }

    // Nothing else would tell the place again if the only question did not fit.
    #[test]
    fn a_letter_without_room_is_asked_again() {
        let mut places = LetterPlaces::default();
        places.follow(place(Instant::now()), Sending::WithoutRoom);
        assert!(places.asked().is_none());
        let again = places.take_pending().unwrap();
        places.follow(again, Sending::Sent);
        assert!(places.pending.is_none() && places.close() && !places.close());
        places.follow(again, Sending::Refused);
        assert!(places.pending.is_none() && places.asked().is_none());
    }

    // The cursor stopped somewhere else, so the letter may be there.
    #[test]
    fn the_other_place_is_asked_once() {
        let now = Instant::now();
        let first = LetterPlace {
            other: Some(7),
            ..place(now)
        };
        let mut places = LetterPlaces::default();
        places.look_elsewhere(&first);
        let second = places.take_pending().unwrap();
        assert_eq!((second.offset, second.other), (7, None));
        places.look_elsewhere(&second);
        assert!(places.pending.is_none());
        // a later change goes before it
        places.note(Some(place(now)));
        places.look_elsewhere(&first);
        assert_eq!(places.pending.unwrap().offset, 3);
    }
}
