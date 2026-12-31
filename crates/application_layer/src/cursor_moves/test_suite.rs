use std::time::Duration;

use domain::{ObjectId, TextGranularity};

use super::*;

const RIGHT: u32 = 0xFF53;
const LETTER_A: u32 = 0x61;
const KEY_NS: u64 = 1_000_000_000;
const MOVED_NS: u64 = KEY_NS + 5_000_000;

fn movement(displacement: i32) -> CursorMovement {
    CursorMovement {
        hour: Instant::now(),
        arrival_ns: MOVED_NS,
        displacement,
        is_system: false,
    }
}

/// The three parts, as the reader has them.
#[derive(Default)]
struct Cursor {
    moves: CursorMoves,
    text: TextArrival,
    insistence: Insistence,
}

impl Cursor {
    fn press(&mut self, symbol: u32, arrival_ns: u64) -> bool {
        self.moves.press((symbol, 0), arrival_ns, &self.text)
    }

    fn take_place(&mut self, is_busy: bool) -> Option<PlaceAsked> {
        self.moves.take_place(&mut self.text, false, is_busy)
    }

    fn keep(&mut self, is_paragraph: Option<bool>, window: Option<u32>) -> Option<KeptKeys> {
        let window = window.and_then(ObjectId::new);
        self.text
            .keep_keys(&mut self.moves, (is_paragraph, window), KEY_NS)
    }

    fn enter(&mut self, kept: KeptKeys, is_silent: bool, now: Instant) {
        self.text.enter(&mut self.moves, kept, is_silent, now);
    }
}

// An arrow pressed and the cursor that it moved.
fn moved(displacement: i32) -> Cursor {
    let mut cursor = Cursor::default();
    assert!(cursor.press(RIGHT, KEY_NS));
    cursor.moves.note(movement(displacement));
    cursor
}

#[test]
fn an_arrow_asks_for_the_place_of_its_movement() {
    let mut cursor = moved(4);
    let place = cursor.take_place(false).unwrap();
    assert_eq!(place.movement.displacement, 4);
    assert_eq!(place.navigation.granularity, TextGranularity::Character);
    assert!(!cursor.moves.is_waiting());
}

// The program and the desktop move the cursor too, and nobody asked for that.
#[test]
fn a_movement_without_a_key_is_not_read() {
    let mut cursor = Cursor::default();
    cursor.moves.note(movement(4));
    assert_eq!(cursor.take_place(false), None);
    // the key may only have come later than its movement
    assert!(cursor.press(RIGHT, KEY_NS));
    assert!(cursor.take_place(false).is_some());
    let mut cursor = moved(4);
    cursor.moves.note(CursorMovement {
        is_system: true,
        ..movement(5)
    });
    assert_eq!(cursor.take_place(false), None);
}

// With a question on its way only the last place waits, and leaving the text leaves it too.
#[test]
fn the_last_place_waits_for_the_reply() {
    let mut cursor = moved(4);
    assert_eq!(cursor.take_place(true), None);
    assert_eq!(cursor.moves.take_next().unwrap().movement.displacement, 4);
    assert_eq!(cursor.moves.take_next(), None);
    let mut cursor = moved(4);
    assert_eq!(cursor.take_place(true), None);
    cursor.moves.cancel();
    assert_eq!(cursor.moves.take_next(), None);
}

// A letter leaves the line of an arrow, but not the one of the paragraph that Enter opened.
#[test]
fn a_key_that_does_not_move_leaves_what_was_asked() {
    let mut cursor = moved(4);
    assert!(!cursor.press(LETTER_A, MOVED_NS + 1));
    let mut cursor = Cursor::default();
    let kept = cursor.keep(Some(true), Some(1));
    cursor.enter(kept.unwrap(), true, Instant::now());
    cursor.moves.note(movement(0));
    assert!(cursor.press(LETTER_A, MOVED_NS - 1));
    assert!(!cursor.press(LETTER_A, MOVED_NS + 1));
}

// Another paragraph of the same window is the same text, and another window is not.
#[test]
fn only_the_same_window_goes_on_in_the_text() {
    let now = Instant::now();
    let mut cursor = Cursor::default();
    for (window, same_text) in [(1, false), (1, true), (2, false)] {
        let kept = cursor.keep(Some(true), Some(window));
        let kept = kept.unwrap();
        assert_eq!(kept.same_text(), same_text, "{window}");
        cursor.enter(kept, true, now);
        assert_eq!(cursor.text.has_context(), !same_text, "{window}");
    }
    assert!(cursor.keep(Some(false), None).is_none());
    let kept = cursor.keep(Some(true), Some(2));
    assert!(!kept.unwrap().same_text());
}

// A click in the text of another window asks for its line, whatever the last arrow was.
#[test]
fn an_arrow_does_not_go_to_the_text_of_another_window() {
    let now = Instant::now();
    for (window, unit) in [(1, TextGranularity::Character), (2, TextGranularity::Line)] {
        for is_known in [true, false] {
            let mut cursor = Cursor::default();
            let kept = cursor.keep(Some(true), Some(1));
            cursor.enter(kept.unwrap(), true, now);
            cursor.moves.note(movement(0));
            cursor.take_place(false);
            assert!(cursor.press(RIGHT, KEY_NS));
            let window = Some(window);
            let kept = cursor.keep(is_known.then_some(true), window.filter(|_| is_known));
            cursor.enter(kept.unwrap(), true, now);
            let place = (true, window.and_then(ObjectId::new));
            cursor.text.meet(&mut cursor.moves, place, (now, MOVED_NS));
            cursor.moves.note(movement(0));
            let place = cursor.take_place(false).unwrap();
            assert_eq!(place.navigation.granularity, unit, "{window:?} {is_known}");
        }
    }
}

// The arrow that brought the cursor still gets its letter when the object is known at last.
#[test]
fn an_unknown_text_keeps_its_arrow_until_it_is_known() {
    let now = Instant::now();
    for is_paragraph in [true, false] {
        let mut cursor = Cursor::default();
        assert!(cursor.press(RIGHT, KEY_NS));
        let kept = cursor.keep(None, None).unwrap();
        cursor.moves.forget_keys();
        cursor.text.leave();
        cursor.enter(kept, false, now);
        assert!(cursor.text.is_unknown());
        let window = ObjectId::new(1).filter(|_| is_paragraph);
        let same_text =
            cursor
                .text
                .meet(&mut cursor.moves, (is_paragraph, window), (now, MOVED_NS));
        assert_eq!(same_text, is_paragraph);
        cursor.moves.note(movement(0));
        let place = cursor.take_place(false);
        let unit = place.map(|place| place.navigation.granularity);
        assert_eq!(unit, is_paragraph.then_some(TextGranularity::Character));
    }
}

// The cursor of a new paragraph that never comes is looked for, once it is late.
#[test]
fn a_late_cursor_is_looked_for() {
    let now = Instant::now();
    let mut cursor = Cursor::default();
    let kept = cursor.keep(Some(true), Some(1));
    cursor.enter(kept.unwrap(), true, now);
    let here = |after| CursorMovement {
        hour: now + Duration::from_millis(after),
        ..movement(AT_CARET)
    };
    cursor.text.look_for(&mut cursor.moves, here(10));
    assert!(!cursor.moves.is_waiting());
    cursor.text.look_for(&mut cursor.moves, here(150));
    let place = cursor.take_place(false).unwrap();
    assert_eq!(place.movement.displacement, AT_CARET);
    assert_eq!(place.navigation.granularity, TextGranularity::Line);
}

// The line of «where am I» is left by a key, unless the key has its own movement on its way.
#[test]
fn a_new_key_leaves_only_the_line_of_an_answer() {
    for (has_movement, leaves) in [(false, true), (true, false)] {
        let mut cursor = Cursor::default();
        cursor.text.follow_answer();
        if has_movement {
            cursor.moves.note(movement(1));
        }
        assert_eq!(cursor.text.leave_answer(&cursor.moves), leaves);
        assert!(!cursor.text.leave_answer(&cursor.moves));
    }
}

// Without an answer it is asked once more, and then the user is told that there is none.
#[test]
fn a_place_without_answer_is_asked_only_twice() {
    let now = Instant::now();
    let mut cursor = moved(4);
    let place = cursor.take_place(false).unwrap();
    cursor.insistence.note(place, now);
    assert_eq!(cursor.insistence.turn(now), InsistenceTurn::Nothing);
    assert_eq!(cursor.insistence.note_unanswered(), InsistenceTurn::Again);
    let before = std::mem::take(&mut cursor.insistence);
    assert_eq!(before.place(), Some(place));
    cursor.insistence.note(place, now);
    cursor.insistence.go_on(&before);
    assert_eq!(cursor.insistence.note_unanswered(), InsistenceTurn::GiveUp);
}

// The question that finds no room is tried again for a second, whatever the times it is tried.
#[test]
fn a_question_without_room_is_not_tried_for_ever() {
    let start = Instant::now();
    let mut cursor = moved(4);
    let place = cursor.take_place(false).unwrap();
    cursor.insistence.note(place, start);
    cursor.insistence.ask_later(start);
    assert_eq!(cursor.insistence.turn(start), InsistenceTurn::Nothing);
    let soon = start + Duration::from_millis(30);
    assert_eq!(cursor.insistence.turn(soon), InsistenceTurn::Again);
    let before = std::mem::take(&mut cursor.insistence);
    cursor.insistence.note(place, soon);
    cursor.insistence.go_on(&before);
    cursor.insistence.ask_later(soon);
    let late = start + Duration::from_millis(1100);
    assert_eq!(cursor.insistence.turn(late), InsistenceTurn::GiveUp);
}
