//! What is asked after each answer, or without it.

use super::*;

// What is asked after a whole text, and after the character at its end if it is asked too.
fn asked_after(text: &str, unit: TextGranularity, next: Option<&str>) -> TextQuestion {
    let end = i32::try_from(text.chars().count()).unwrap();
    let mut place = TextPlace::starting(Some(0), unit);
    let piece = piece_of(&mut place, &came(text, (0, end), unit));
    place.go_on(&piece, None);
    if let Some(next) = next {
        assert_eq!(place.ask(place.unit()), TextQuestion::At(end, CHARACTER));
        let range = (end, end + i32::try_from(next.chars().count()).unwrap());
        step_after(&mut place, &came(next, range, CHARACTER));
    }
    place.ask(place.unit())
}

// The text after a line or a sentence may be only one letter, and no separator is needed before it.
#[test]
fn a_text_without_separator_loses_no_letter() {
    for (text, unit, next, place) in [
        ("abc", LINE, None, 3),
        ("abc\n", LINE, None, 4),
        ("One.", SENTENCE, Some(" "), 5),
        ("One.\n", SENTENCE, None, 5),
        ("One. ", SENTENCE, None, 5),
        ("好。", SENTENCE, Some("甲"), 2),
    ] {
        let question = asked_after(text, unit, next);
        assert_eq!(question, TextQuestion::At(place, unit), "{text}");
    }
}

// The character after a sentence does not come: the text is over, or the next one is asked as before.
#[test]
fn a_sentence_without_a_next_character_ends_the_text() {
    for is_answered in [true, false] {
        let mut place = TextPlace::starting(Some(0), SENTENCE);
        let piece = piece_of(&mut place, &came("One.", (0, 4), SENTENCE));
        place.go_on(&piece, None);
        if is_answered {
            let step = step_after(&mut place, &came("", (4, 4), CHARACTER));
            assert_eq!(step, NextStep::NextObject);
        } else {
            assert_eq!(place.fail(CHARACTER, None, true), NextStep::Ask(SENTENCE));
            assert_eq!(place.ask(SENTENCE), TextQuestion::At(5, SENTENCE));
        }
    }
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
    // the separator may have been left out
    assert_eq!(place.ask(place.unit()), TextQuestion::At(14, CHARACTER));
    step_after(&mut place, &came(" ", (14, 15), CHARACTER));
    assert_eq!(place.ask(place.unit()), TextQuestion::At(15, SENTENCE));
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
