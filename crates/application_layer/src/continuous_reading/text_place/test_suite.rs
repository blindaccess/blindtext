//! What is asked after each answer, or without it.

use super::*;

// The line [0, 3) of "abcXdef" is followed by a line with only the letter at 3.
#[test]
fn a_line_without_separator_loses_no_letter() {
    assert_eq!(place_after(3, "abc", TextGranularity::Line), 3);
    assert_eq!(place_after(4, "abc\n", TextGranularity::Line), 4);
    assert_eq!(place_after(4, "One.", TextGranularity::Sentence), 5);
    assert_eq!(place_after(5, "One.\n", TextGranularity::Sentence), 5);
    // the space already came, so the next sentence may be the only letter after it
    assert_eq!(place_after(5, "One. ", TextGranularity::Sentence), 5);
}

const LINE: TextGranularity = TextGranularity::Line;
const SENTENCE: TextGranularity = TextGranularity::Sentence;
const CHARACTER: TextGranularity = TextGranularity::Character;

// A text that came from where it was asked.
fn came(text: &str, (start, end): (i32, i32), unit: TextGranularity) -> ReceivedText<'_> {
    ReceivedText {
        text,
        asked: start,
        start,
        end,
        is_trimmed: false,
        unit,
    }
}

// What has to be done after a text without anything to say.
fn step_after(place: &mut TextPlace, received: &ReceivedText<'_>) -> NextStep {
    match place.receive(received) {
        Received::Nothing(step) => step,
        Received::Piece(piece) => panic!("{piece:?}"),
    }
}

// Take a text that has something to say.
fn piece_of<'a>(place: &mut TextPlace, received: &ReceivedText<'a>) -> Piece<'a> {
    match place.receive(received) {
        Received::Piece(piece) => piece,
        Received::Nothing(step) => panic!("{step:?}"),
    }
}

#[test]
fn a_long_sentence_is_asked_by_parts_until_its_end() {
    let mut place = TextPlace::starting(Some(0), SENTENCE);
    assert_eq!(place.ask(SENTENCE), TextQuestion::At(0, SENTENCE));
    let piece = piece_of(&mut place, &came("One two three.", (0, 14), SENTENCE));
    assert!(piece.is_whole(piece.text.len()) && !piece.is_whole(7));
    place.go_on(&piece, Some(7));
    assert!(!place.is_after_a_line());
    assert_eq!(place.ask(SENTENCE), TextQuestion::Between(7..14));
    let piece = piece_of(&mut place, &came(" three.", (7, 14), SENTENCE));
    place.go_on(&piece, None);
    // the separator was left out
    assert_eq!(place.ask(SENTENCE), TextQuestion::At(15, SENTENCE));
}

// A trimmed text ends in a whole word, and the reading goes on inside it.
#[test]
fn a_text_that_was_trimmed_is_never_whole() {
    let mut place = TextPlace::starting(Some(0), SENTENCE);
    let mut received = came("One two thr", (0, 40), SENTENCE);
    received.is_trimmed = true;
    let piece = piece_of(&mut place, &received);
    assert!(!piece.is_whole(piece.text.len()));
    place.go_on(&piece, Some(7));
    assert_eq!(place.ask(SENTENCE), TextQuestion::Between(7..40));
    // nothing more comes from it, so the next text starts at its end
    let step = step_after(&mut place, &came("", (7, 7), SENTENCE));
    assert_eq!(step, NextStep::AfterText);
    assert_eq!(place.ask(SENTENCE), TextQuestion::At(40, SENTENCE));
}

#[test]
fn an_empty_text_is_a_blank_line_or_the_end() {
    let mut place = TextPlace::starting(Some(5), SENTENCE);
    let step = step_after(&mut place, &came("", (5, 5), SENTENCE));
    assert_eq!(step, NextStep::Ask(LINE));
    let step = step_after(&mut place, &came("", (5, 5), LINE));
    assert_eq!(step, NextStep::Ask(CHARACTER));
    // a character came, so the line was blank
    let step = step_after(&mut place, &came("\n", (5, 6), CHARACTER));
    assert_eq!(step, NextStep::Ask(LINE));
    assert_eq!(place.ask(LINE), TextQuestion::At(6, LINE));
    let step = step_after(&mut place, &came("", (6, 6), CHARACTER));
    assert_eq!(step, NextStep::NextObject);
}

#[test]
fn a_failure_falls_back_before_it_breaks_the_reading() {
    let mut place = TextPlace::starting(Some(0), SENTENCE);
    assert_eq!(place.fail(SENTENCE, None, false), NextStep::Ask(LINE));
    assert_eq!(place.fail(LINE, None, false), NextStep::Break);
    assert_eq!(place.fail(CHARACTER, None, true), NextStep::NextObject);
    assert_eq!(place.fail(CHARACTER, None, false), NextStep::Break);
}

// Only without the place of the cursor the reading starts at the beginning.
#[test]
fn a_reading_from_the_cursor_asks_its_line_or_starts_again() {
    for (cursor, expected) in [
        (Some(30), TextQuestion::At(30, LINE)),
        (None, TextQuestion::At(0, SENTENCE)),
    ] {
        let mut place = TextPlace::starting(None, SENTENCE);
        assert_eq!(place.ask(SENTENCE), TextQuestion::AtCursor(SENTENCE));
        assert_eq!(
            place.fail(SENTENCE, cursor, true),
            NextStep::Ask(place.unit())
        );
        assert_eq!(place.ask(place.unit()), expected);
    }
}

// The rest of a sentence is asked once more, and is never skipped in silence.
#[test]
fn the_rest_of_a_sentence_is_asked_twice() {
    let mut place = TextPlace::starting(Some(0), SENTENCE);
    let piece = piece_of(&mut place, &came("One two three.", (0, 14), SENTENCE));
    place.go_on(&piece, Some(3));
    assert_eq!(place.fail(SENTENCE, None, true), NextStep::Ask(SENTENCE));
    assert_eq!(place.fail(SENTENCE, None, true), NextStep::Break);
}
