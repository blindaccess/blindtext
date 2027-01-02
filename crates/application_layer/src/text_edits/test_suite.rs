use domain::ReferenceObject;

use super::*;

const FIELD: ReferenceObject<'static> = ReferenceObject {
    sender: ":1.7",
    path: "/field",
};

fn key(edition: EditionConfirmed, cause: u32, arrival_ns: u64) -> EditKey {
    EditKey {
        edition,
        cause,
        arrival_ns,
        had_selection: false,
    }
}

// A change that an application told at this time.
fn piece(hour: u64, kind: ChangeText, text: &str) -> EditedPiece {
    read(hour, kind, text, false).unwrap()
}

fn read(hour: u64, kind: ChangeText, text: &str, is_qt: bool) -> Option<EditedPiece> {
    let change = WrittenChange {
        object: FIELD,
        kind: Some(kind),
        text: Some(text),
        start: 0,
        length: i32::try_from(text.chars().count()).unwrap(),
    };
    EditedPiece::read(&change, hour, || is_qt)
}

#[test]
fn qt_confirms_an_edit_without_its_doubtful_words() {
    let words = |text, kind, is_qt| {
        let piece = read(1, kind, text, is_qt).unwrap();
        piece.words.as_str().to_owned()
    };
    for text in [" ", "    "] {
        assert_eq!(words(text, ChangeText::Deletion, true), "");
        assert_eq!(words(text, ChangeText::Deletion, false), text);
    }
    let paragraph = "inea uno\u{2029}";
    assert_eq!(words(paragraph, ChangeText::Insertion, true), "");
    assert_eq!(words(paragraph, ChangeText::Insertion, false), paragraph);
    for kind in [ChangeText::Insertion, ChangeText::Deletion] {
        assert_eq!(words("i", kind, true), "i");
    }
}

// A change without words nor length, or that is not one of a text, says nothing.
#[test]
fn an_empty_change_is_not_a_piece() {
    assert!(read(1, ChangeText::Deletion, "", false).is_none());
    let change = WrittenChange {
        object: FIELD,
        kind: None,
        text: Some("text"),
        start: 0,
        length: 4,
    };
    assert!(EditedPiece::read(&change, 1, || false).is_none());
}

// Two unknown objects write at once: a password never lends its text to the other one.
#[test]
fn only_the_text_of_the_allowed_writer_is_said() {
    let mut edits = TextEdits::default();
    edits.save_key(key(EditionConfirmed::Stuck, 5, 1));
    for (writer, text) in [(0, "secreto"), (1, "público")] {
        edits.save_piece(
            Author::Unknown(writer),
            piece(2, ChangeText::Insertion, text),
        );
    }
    assert!(edits.may_meet() && edits.take_next(3).is_none());
    edits.settle_author(1, true);
    edits.settle_author(0, false);
    let said = edits.take_next(3).map(|(_, piece)| piece.words);
    assert_eq!(said.as_ref().map(TextFixed::as_str), Some("público"));
    assert!(!edits.may_meet() && edits.pieces.is_empty());
}

// Whoever says a change can ask first if its object is still public.
#[test]
fn a_change_keeps_the_object_that_wrote_it() {
    let mut edits = TextEdits::default();
    edits.save_key(key(EditionConfirmed::Stuck, 5, 1));
    edits.save_piece(Author::Known, piece(2, ChangeText::Insertion, "secreto"));
    let source = edits.take_next(3).map(|(_, piece)| piece.source);
    assert_eq!(source, ObjectAddress::from_reference(FIELD));
}

#[test]
fn a_deletion_from_before_does_not_confirm_the_next_key() {
    let mut edits = TextEdits::default();
    edits.save_piece(Author::Known, piece(4, ChangeText::Deletion, "a"));
    edits.save_key(key(EditionConfirmed::Erasure, 5, 5));
    assert!(edits.take_next(6).is_none());
    edits.save_piece(Author::Known, piece(6, ChangeText::Deletion, "b"));
    assert_eq!(edits.take_next(7).map(|(key, _)| key.cause), Some(5));
}

// Two letters that are deleted quickly are both said, each one with its key.
#[test]
fn two_quick_deletions_are_both_confirmed() {
    let mut edits = TextEdits::default();
    for (cause, arrival_ns) in [(5, 1), (6, 2)] {
        edits.save_key(key(EditionConfirmed::Erasure, cause, arrival_ns));
    }
    for hour in [3, 4] {
        edits.save_piece(Author::Known, piece(hour, ChangeText::Deletion, "a"));
    }
    let mut next = || {
        edits
            .take_next(5)
            .map(|(key, piece)| (key.cause, piece.hour))
    };
    assert_eq!([next(), next(), next()], [Some((5, 3)), Some((6, 4)), None]);
}

// What was cut and the letter that was erased right after it come late, together or one by one.
#[test]
fn a_cut_and_a_deletion_keep_their_order() {
    for together in [true, false] {
        let mut edits = TextEdits::default();
        edits.save_key(key(EditionConfirmed::Cutoff, 5, 1));
        edits.save_key(key(EditionConfirmed::Erasure, 6, 2));
        edits.save_piece(Author::Known, piece(3, ChangeText::Deletion, "frase"));
        if !together {
            assert!(edits.take_next(3).is_none());
            assert_eq!(edits.doubt_ends(3), Some(3 + DOUBT_NS));
        }
        edits.save_piece(Author::Known, piece(4, ChangeText::Deletion, "x"));
        let mut next = || {
            let (key, piece) = edits.take_next(5)?;
            Some((key.cause, piece.words.as_str().to_owned()))
        };
        let expected = [
            Some((5, "frase".to_owned())),
            Some((6, "x".to_owned())),
            None,
        ];
        assert_eq!([next(), next(), next()], expected);
        assert_eq!(edits.doubt_ends(5), None);
    }
}

// The letter that was erased after a cut may come much later than what was cut.
#[test]
fn a_cut_of_something_does_not_wait_for_the_deletion() {
    let mut edits = TextEdits::default();
    edits.save_key(EditKey {
        had_selection: true,
        ..key(EditionConfirmed::Cutoff, 5, 1)
    });
    edits.save_key(key(EditionConfirmed::Erasure, 6, 2));
    edits.save_piece(Author::Known, piece(3, ChangeText::Deletion, "frase"));
    assert_eq!(edits.doubt_ends(60_000_000), None);
    let first = edits.take_next(60_000_000).unwrap();
    assert_eq!((first.0.cause, first.1.words.as_str()), (5, "frase"));
    edits.save_piece(Author::Known, piece(100_000_000, ChangeText::Deletion, "x"));
    let second = edits.take_next(100_000_000).unwrap();
    assert_eq!((second.0.cause, second.1.words.as_str()), (6, "x"));
}

// Nothing was selected, so the cut changed nothing and the only change is of the other key.
#[test]
fn a_cut_of_nothing_does_not_take_the_deletion() {
    let mut edits = TextEdits::default();
    edits.save_key(key(EditionConfirmed::Cutoff, 5, 1));
    edits.save_key(key(EditionConfirmed::Erasure, 6, 2));
    edits.save_piece(Author::Known, piece(3, ChangeText::Deletion, "x"));
    assert!(edits.take_next(4).is_none());
    let later = edits.take_next(3 + DOUBT_NS).map(|(key, _)| key.cause);
    assert_eq!(later, Some(6));
}

#[test]
fn a_paste_does_not_confirm_the_deletion_of_the_selection() {
    let mut edits = TextEdits::default();
    edits.save_key(key(EditionConfirmed::Stuck, 5, 1));
    edits.save_piece(Author::Known, piece(2, ChangeText::Deletion, "old"));
    assert!(edits.take_next(2).is_none());
    edits.save_piece(Author::Known, piece(3, ChangeText::Insertion, "new"));
    assert_eq!(edits.take_next(3).map(|(_, piece)| piece.hour), Some(3));
}

// An empty clipboard pastes nothing, and the next letter is only a letter.
#[test]
fn a_letter_typed_later_is_not_what_was_pasted() {
    for (text, hour, expected) in [
        ("g", 30, false),
        ("g", 10, true),
        ("hello", 30, true),
        // the address bar puts its proposal together with the letter
        ("gmail.com", 30, false),
        ("Gmail.com", 30, false),
        ("gmail.com", 10, true),
    ] {
        let mut edits = TextEdits::default();
        edits.save_key(key(EditionConfirmed::Stuck, 5, 1));
        edits.note_typing('g', 20);
        edits.save_piece(Author::Known, piece(hour, ChangeText::Insertion, text));
        assert_eq!(edits.take_next(40).is_some(), expected, "{text} {hour}");
    }
}

// Neither a key nor a change waits for ever, and another field starts with nothing.
#[test]
fn what_waits_too_long_is_left() {
    let mut edits = TextEdits::default();
    edits.save_key(key(EditionConfirmed::Erasure, 5, 1));
    let late = 2 + VALIDITY_NS;
    edits.save_piece(Author::Known, piece(late, ChangeText::Deletion, "a"));
    assert!(edits.take_next(late).is_none() && !edits.may_meet());
    edits.save_key(key(EditionConfirmed::Erasure, 6, late));
    assert!(edits.may_meet());
    edits.clear();
    assert!(!edits.may_meet() && edits.take_next(late).is_none());
}
