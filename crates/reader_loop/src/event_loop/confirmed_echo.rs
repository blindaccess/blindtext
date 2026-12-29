//! Says the letters that the application confirms, with what the keyboard and the voice need for it.

use application_layer::{
    typed_letters::{ConfirmedLetter, LateLetters, PendingLetters, TypedKey, WrittenChange},
    voice_port::VoiceMark,
};
use domain::{AccessibleEvent, Happening};
use std::time::Instant;

mod dead_key;
mod field;
mod late_letters;
pub(super) use dead_key::is_dead_key;
pub(super) use field::Field;
pub(super) mod piece;
mod typed_over;

/// The letters of the focus, from the key to the voice.
pub(super) struct ConfirmedEcho {
    pub(super) piece: piece::FragmentEcho,
    pub(super) dead_key: dead_key::DeadKey,
    pub(super) letters: PendingLetters,
    over: typed_over::TypedOver,
    late: LateLetters,
    /// The mark of the voice for the last letter.
    last_voice: Option<VoiceMark>,
}

impl ConfirmedEcho {
    pub(super) fn new() -> Self {
        Self {
            piece: piece::FragmentEcho::new(),
            dead_key: dead_key::DeadKey::default(),
            letters: PendingLetters::default(),
            over: typed_over::TypedOver::new(),
            late: LateLetters::default(),
            last_voice: None,
        }
    }

    // Keep a key until its letter comes.
    pub(super) fn save_key(
        &mut self,
        (character, cause): (char, u32),
        hour: Instant,
        (arrival_ns, travels): (Option<u64>, bool),
    ) {
        self.letters.save_key(TypedKey {
            character,
            composed: self.dead_key.take_composed(character),
            cause,
            hour,
            arrival_ns,
            travels,
        });
    }

    // The focus is another one: only the keys that may be for it stay.
    pub(super) fn move_to_new_focus(&mut self) {
        self.letters.leave_field(true);
        self.over.places.note(None);
        self.late = LateLetters::default();
    }

    pub(super) fn discard_item(&mut self) {
        self.dead_key = dead_key::DeadKey::default();
        self.letters.leave_field(false);
        self.over.places.note(None);
        self.late = LateLetters::default();
    }

    pub(super) fn has_letters(&self) -> bool {
        self.letters.has_keys() || self.late.has_held()
    }

    // Tell whether some letter may be said now, or asked.
    pub(super) fn has_work(&self) -> bool {
        self.late.has_held() || self.letters.may_meet() || self.waits_for_letter()
    }

    // Take the next letter that can be said. The keys that waited for a place have their insertion.
    pub(super) fn take_next(&mut self, now: Instant) -> Option<ConfirmedLetter> {
        if let Some(held) = self.late.take_held() {
            return Some(held);
        }
        let letter = self.letters.take_next(now)?;
        self.over.places.note(None);
        Some(letter)
    }

    // What was refused before does not count for the letter that is tried now.
    pub(super) const fn forget_refusal(&mut self) {
        self.late.forget_refusal();
    }

    // Keep a letter that the voice had no room for, and tell whether it was so.
    pub(super) fn hold_refused(&mut self, letter: &ConfirmedLetter) -> bool {
        self.late.hold_refused(letter)
    }
}

// What an event tells about a text.
pub(super) fn change_of<'a>(event: &AccessibleEvent<'a>) -> WrittenChange<'a> {
    let (start, length) = match event.what {
        Happening::Text { start, length, .. } => (start, length),
        _ => (0, 0),
    };
    WrittenChange {
        object: event.source,
        kind: event.change_by_user(),
        text: event.text(),
        start,
        length,
    }
}

#[cfg(test)]
mod test_suite {
    use application_layer::typed_letters::Author;
    use domain::{ChangeText, KeyEvent, ReferenceObject};

    use super::*;

    // Write a letter in a field.
    fn write(echo: &mut ConfirmedEcho, letter: &str, now: Instant) {
        let change = WrittenChange {
            object: ReferenceObject {
                sender: ":1.7",
                file_path: "/field",
            },
            kind: Some(ChangeText::Insertion),
            text: Some(letter),
            start: 0,
            length: 1,
        };
        echo.letters.save_change(change, Author::Known, (now, 0));
    }

    // The accent of a dead key is for the next key only.
    #[test]
    fn a_dead_key_confirms_the_accented_letter() {
        let now = Instant::now();
        let mut echo = ConfirmedEcho::new();
        let accent = KeyEvent {
            released_resource: false,
            current_status: 0,
            symbol: 0xfe51,
            unichar: 0,
            source_code: 0,
        };
        echo.dead_key.observe(accent, false);
        echo.save_key(('a', 2), now, (None, false));
        write(&mut echo, "á", now);
        let letter = echo.take_next(now).unwrap();
        assert_eq!((letter.character, letter.cause), ('á', 2));
        assert!(echo.dead_key.take_composed('a').is_none());
    }

    // The voice had no room for a letter, which goes before the next one until the focus changes.
    #[test]
    fn a_letter_without_room_goes_first() {
        let now = Instant::now();
        for moves in [false, true] {
            let mut echo = ConfirmedEcho::new();
            for (letter, cause) in [('a', 1), ('b', 2)] {
                echo.save_key((letter, cause), now, (None, false));
                write(&mut echo, &letter.to_string(), now);
            }
            let first = echo.take_next(now).unwrap();
            echo.late.refuse(now);
            assert!(echo.hold_refused(&first) && echo.has_work());
            if moves {
                echo.move_to_new_focus();
            }
            let next = echo.take_next(now).map(|letter| letter.character);
            assert_eq!(next, (!moves).then_some('a'));
            assert_eq!(echo.has_letters(), !moves);
        }
    }
}
