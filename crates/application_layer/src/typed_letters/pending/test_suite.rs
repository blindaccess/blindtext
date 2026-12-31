use std::time::{Duration, Instant};

use domain::{ChangeText, ObjectAddress, ReferenceObject};

use super::*;

impl PendingLetters {
    // Keep an insertion as if an object had written it.
    fn save_insertion(&mut self, insertion: Insertion) {
        let source = ReferenceObject {
            sender: ":1.7",
            path: "/field",
        };
        self.save_written(Written {
            author: Author::Known,
            source: ObjectAddress::from_reference(source).unwrap(),
            insertion,
            rewrite: None,
        });
    }
}

fn lost(letters: &mut PendingLetters) -> (u32, u32) {
    let lost = std::mem::take(&mut letters.lost);
    (lost.keys, lost.insertions)
}

// A change of the whole text of an object, from its beginning.
fn change<'a>(path: &'a str, kind: ChangeText, text: &'a str) -> WrittenChange<'a> {
    WrittenChange {
        object: ReferenceObject {
            sender: ":1.7",
            path,
        },
        kind: Some(kind),
        text: Some(text),
        start: 0,
        length: i32::try_from(text.chars().count()).unwrap(),
    }
}

fn said(letters: &mut PendingLetters, now: Instant) -> Option<(char, i32, String)> {
    let echo = letters.take_next(now)?;
    let file_path = echo.source.as_reference().path.to_owned();
    Some((echo.character, echo.place, file_path))
}

// Two objects write the same letter at once, and the first one turns out to be a password.
#[test]
fn a_forbidden_writer_does_not_silence_another_one() {
    let now = Instant::now();
    let mut echo = PendingLetters::default();
    echo.save_key(typed('a', 1, now));
    let letter = |file_path| change(file_path, ChangeText::Insertion, "a");
    echo.save_change(letter("/password"), Author::Unknown(0), (now, 0));
    echo.save_change(letter("/paragraph"), Author::Known, (now, 0));
    // the same object repeats its own event
    echo.save_change(letter("/paragraph"), Author::Known, (now, 0));
    echo.settle_author(0, false);
    assert_eq!(
        said(&mut echo, now),
        Some(('a', 0, "/paragraph".to_owned()))
    );
    assert!(echo.insertions.is_empty());
}

// A letter typed while the application opens another field is said when that field writes it.
#[test]
fn a_letter_typed_before_the_focus_arrives_is_not_lost() {
    let now = Instant::now();
    let mut echo = PendingLetters::default();
    echo.save_key(typed('q', 1, now));
    echo.save_key(TypedKey {
        travels: true,
        ..typed('l', 2, now)
    });
    echo.leave_field(true);
    // the first key was typed where the reader did not know if it was secret
    for letter in ["q", "l"] {
        echo.save_change(
            change("/bar", ChangeText::Insertion, letter),
            Author::Known,
            (now, 0),
        );
    }
    assert_eq!(said(&mut echo, now).map(|(letter, ..)| letter), Some('l'));
    assert!(echo.take_next(now).is_none());
}

// A key that wrote nothing two fields ago does not take what another key writes now.
#[test]
fn a_change_without_its_letter_is_of_a_near_key() {
    let now = Instant::now();
    for (fields, expected) in [(1, 'q'), (2, 'w')] {
        let mut echo = PendingLetters::default();
        echo.save_key(TypedKey {
            travels: true,
            ..typed('q', 1, now)
        });
        for _ in 0..fields {
            echo.leave_field(true);
        }
        echo.save_key(typed('w', 2, now));
        let unread = WrittenChange {
            text: None,
            ..change("/third", ChangeText::Insertion, "w")
        };
        echo.save_change(unread, Author::Known, (now, 0));
        let letter = echo.take_next(now).map(|letter| letter.character);
        assert_eq!(letter, Some(expected), "{fields}");
    }
}

// A key without its letter leaves the memory by itself.
#[test]
fn a_key_that_wrote_nothing_is_forgotten() {
    let now = Instant::now();
    let mut echo = PendingLetters::default();
    echo.save_key(typed('a', 1, now));
    echo.forget_old_keys(now + VALIDITY);
    assert!(echo.has_keys());
    echo.forget_old_keys(now + VALIDITY * 3);
    assert!(!echo.has_keys());
}

// A slow application writes its whole text again long after the key.
#[test]
fn a_slow_rewrite_still_confirms_its_letter() {
    let now = Instant::now();
    let mut echo = PendingLetters::default();
    echo.save_key(TypedKey {
        arrival_ns: Some(0),
        ..typed('x', 1, now)
    });
    for (kind, text, ns) in [
        (ChangeText::Deletion, "ab", 700_000_000),
        (ChangeText::Insertion, "abx", 700_000_020),
    ] {
        echo.save_change(change("/field", kind, text), Author::Known, (now, ns));
    }
    assert_eq!(said(&mut echo, now).map(|(letter, ..)| letter), Some('x'));
}

// The application counts an emoji as two places, or as one, and says no place of the cursor.
#[test]
fn a_field_with_an_emoji_confirms_its_new_letter() {
    let now = Instant::now();
    for (lengths, place) in [([3, 4], 3), ([2, 3], 2)] {
        let mut echo = PendingLetters::default();
        echo.save_key(TypedKey {
            arrival_ns: Some(0),
            ..typed('x', 1, now)
        });
        let changes = [
            (ChangeText::Deletion, "a😀"),
            (ChangeText::Insertion, "a😀x"),
        ];
        for ((kind, text), length) in changes.into_iter().zip(lengths) {
            let change = WrittenChange {
                length,
                ..change("/field", kind, text)
            };
            echo.save_change(change, Author::Known, (now, 0));
        }
        let letter = said(&mut echo, now).map(|(letter, place, _)| (letter, place));
        assert_eq!(letter, Some(('x', place)));
    }
}

// A field that writes its whole text again confirms the letter that is new in it.
#[test]
fn a_field_written_again_confirms_its_new_letter() {
    let now = Instant::now();
    let written = |key, eraser, before, after| {
        let mut echo = PendingLetters::default();
        echo.save_key(TypedKey {
            arrival_ns: Some(0),
            ..typed(key, 1, now)
        });
        echo.save_change(
            change(eraser, ChangeText::Deletion, before),
            Author::Known,
            (now, 10),
        );
        echo.save_change(
            change("/field", ChangeText::Insertion, after),
            Author::Known,
            (now, 20),
        );
        said(&mut echo, now).map(|(letter, place, _)| (letter, place))
    };
    assert_eq!(written('x', "/field", "ab", "abx"), Some(('x', 2)));
    assert_eq!(written('a', "/field", "ab", "aba"), Some(('a', 2)));
    // a proposal takes the place of another one, and the letter is the first
    assert_eq!(
        written('g', "/field", "gmail.co", "gmail.com"),
        Some(('g', 0))
    );
    // what another object removed says nothing of this one
    assert_eq!(written('x', "/other", "ab", "abx"), None);
}

// The key before wrote nothing, and its letter is already in the text.
#[test]
fn a_key_that_wrote_nothing_does_not_take_the_next_letter() {
    let now = Instant::now();
    let mut echo = PendingLetters::default();
    let later = now + Duration::from_millis(500);
    echo.save_key(TypedKey {
        arrival_ns: Some(0),
        ..typed('a', 1, now)
    });
    echo.save_key(TypedKey {
        arrival_ns: Some(500_000_000),
        ..typed('x', 2, later)
    });
    for (kind, text, hour) in [
        (ChangeText::Deletion, "ab", 500_000_010),
        (ChangeText::Insertion, "abx", 500_000_020),
    ] {
        echo.save_change(change("/field", kind, text), Author::Known, (later, hour));
    }
    let confirmed = echo.take_next(later).unwrap();
    assert_eq!(
        (confirmed.character, confirmed.cause, confirmed.place),
        ('x', 2, 2)
    );
    assert!(echo.take_next(later).is_none());
}

// Only a key after a dead key confirms the accented letter.
#[test]
fn confirms_the_inserted_accented_character() {
    let now = Instant::now();
    let mut echo = PendingLetters::default();
    let insertion = Insertion {
        hour: now,
        character: Some('á'),
        place: 1,
        replaced_ns: None,
    };
    echo.save_key(typed('a', 1, now));
    echo.save_insertion(insertion);
    assert!(echo.take_next(now).is_none());
    echo.leave_field(false);
    echo.save_key(TypedKey {
        composed: Some('á'),
        ..typed('a', 2, now)
    });
    echo.save_insertion(insertion);
    assert_eq!(
        echo.take_next(now).map(|echo| (echo.character, echo.cause)),
        Some(('á', 2))
    );
}

#[test]
fn two_connections_can_deliver_insert_before_other_events() {
    let now = Instant::now();
    let mut letters = PendingLetters::default();
    letters.save_insertion(Insertion {
        hour: now,
        character: Some('w'),
        place: 1,
        replaced_ns: None,
    });
    assert!(letters.take_next(now).is_none());
    letters.save_key(typed('w', 1, now));
    assert_eq!(letters.take_next(now).map(|letters| letters.cause), Some(1));
}

// A repeated insertion confirms one key and leaves the next key to its own insertion.
#[test]
fn repeated_insertion_confirms_a_single_key() {
    let now = Instant::now();
    let mut letters = PendingLetters::default();
    let written = |character, place| Insertion {
        hour: now,
        character: Some(character),
        place,
        replaced_ns: None,
    };
    letters.save_key(typed('a', 1, now));
    letters.save_insertion(written('a', 0));
    letters.save_insertion(written('a', 0));
    assert_eq!(letters.take_next(now).map(|echo| echo.cause), Some(1));
    letters.save_key(typed('a', 2, now));
    assert!(letters.take_next(now).is_none());
    letters.save_insertion(written('a', 1));
    assert_eq!(
        letters.take_next(now).map(|echo| (echo.cause, echo.place)),
        Some((2, 1))
    );
}

// An insertion that waited behind a burst still confirms its key on the clock of the events.
#[test]
fn insertion_behind_a_burst_confirms_on_the_events_clock() {
    let received = Instant::now();
    let key_hour = received + Duration::from_millis(8);
    let mut letters = PendingLetters::default();
    letters.save_key(typed('e', 6, key_hour));
    letters.save_insertion(Insertion {
        hour: received,
        character: Some('e'),
        place: 3,
        replaced_ns: None,
    });
    assert_eq!(
        letters
            .take_next(received + VALIDITY + Duration::from_millis(160))
            .map(|echo| echo.cause),
        Some(6)
    );
    letters.save_key(typed('n', 7, key_hour));
    assert!(
        letters
            .take_next(key_hour + VALIDITY + Duration::from_millis(1))
            .is_none()
    );
    assert_eq!(lost(&mut letters), (1, 0));
}

#[test]
fn key_without_insert_does_not_shift_next_echo() {
    let now = Instant::now();
    let mut letters = PendingLetters::default();
    letters.save_key(typed('q', 1, now));
    letters.save_insertion(Insertion {
        hour: now,
        character: Some('w'),
        place: 1,
        replaced_ns: None,
    });
    assert!(letters.take_next(now).is_none());
    letters.save_key(typed('w', 2, now));
    assert_eq!(
        letters.take_next(now).map(|letters| letters.character),
        Some('w')
    );
    assert_eq!(lost(&mut letters), (1, 0));
}

#[test]
fn expired_insert_does_not_confirm_another_key() {
    let before = Instant::now();
    let now = before + VALIDITY + Duration::from_millis(1);
    let mut letters = PendingLetters::default();
    letters.save_insertion(Insertion {
        hour: before,
        character: Some('c'),
        place: 1,
        replaced_ns: None,
    });
    letters.save_key(typed('c', 2, now));
    assert!(letters.take_next(now).is_none());
    assert_eq!(lost(&mut letters), (0, 1));
}

#[test]
fn replacement_confirms_only_key_before_deletion() {
    let now = Instant::now();
    let mut letters = PendingLetters::default();
    letters.save_key(TypedKey {
        arrival_ns: Some(210),
        ..typed('b', 1, now)
    });
    letters.save_insertion(Insertion {
        hour: now,
        character: Some('b'),
        place: 2,
        replaced_ns: Some(200),
    });
    assert!(letters.take_next(now).is_none());
    letters.save_key(TypedKey {
        arrival_ns: Some(180),
        ..typed('b', 2, now)
    });
    assert_eq!(letters.take_next(now).map(|letters| letters.cause), Some(2));
}

#[test]
fn empty_insertion_preserves_key_order() {
    let now = Instant::now();
    let mut letters = PendingLetters::default();
    letters.save_key(typed('q', 1, now));
    letters.save_key(typed('w', 2, now));
    letters.save_insertion(Insertion {
        hour: now,
        character: None,
        place: 1,
        replaced_ns: None,
    });
    assert_eq!(letters.take_next(now).map(|letters| letters.cause), Some(1));
    assert_eq!(lost(&mut letters), (0, 0));
}
