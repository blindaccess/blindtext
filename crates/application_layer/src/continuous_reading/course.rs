//! The way of a reading through the objects of a document.

use domain::{TextGranularity, TraversalStream};

use super::EndOfWait;
use super::sounded_parts::SoundedParts;
use super::text_place::TextPlace;

/// Objects that a reading remembers, to notice that it goes around in circles.
const RECENT_OBJECTS: usize = 16;

/// A reading: the object where it is, its place in the text and the parts that sounded.
pub struct ReadingCourse<O> {
    pub text: TextPlace,
    traversal: TraversalStream<O, RECENT_OBJECTS>,
    sounded: SoundedParts<O>,
    /// The voice could not say the last part, and it was given again.
    said_again: bool,
}

/// What to do once the last part has ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heard {
    /// It did not sound, so it is asked again.
    Again,
    /// The voice failed twice with it, and the user has to know.
    NeverSaid,
    Sounded,
}

impl<O: Copy + Eq> ReadingCourse<O> {
    /// Starts in an object, at the cursor. Without its place, the application knows it.
    pub fn starting(object: O, cursor: Option<i32>, unit: TextGranularity) -> Self {
        Self {
            text: TextPlace::starting(cursor, unit),
            traversal: TraversalStream::new(object),
            sounded: SoundedParts::starting(object, cursor.unwrap_or(0)),
            said_again: false,
        }
    }

    /// The object that is being read.
    #[must_use]
    pub const fn object(&self) -> &O {
        self.traversal.current_item()
    }

    /// Goes on to another object, unless the reading has been there.
    pub fn enter(&mut self, object: O) -> bool {
        let is_new = self.traversal.approve(object);
        if is_new {
            self.text.enter_object();
        }
        is_new
    }

    /// Notes what became of the last part, which started here.
    pub fn note_end(&mut self, end: EndOfWait, start: i32) -> Heard {
        let has_failed = end == EndOfWait::Failed;
        if end == EndOfWait::LeftOut || has_failed && !self.said_again {
            self.said_again |= has_failed;
            self.text.repeat_from(start);
            return Heard::Again;
        }
        self.said_again = false;
        if has_failed {
            return Heard::NeverSaid;
        }
        let end = self.text.end_of_part();
        self.sounded.note(*self.object(), start, end);
        Heard::Sounded
    }

    /// Goes on from the last part, which started here and was cut before it sounded.
    pub fn give_up(&mut self, start: i32) {
        self.text.repeat_from(start);
    }

    /// Returns to the part before the one that sounds.
    pub fn go_back(&mut self) {
        let Some((object, start, is_piece)) = self.sounded.step_back() else {
            return;
        };
        if *self.object() != object {
            self.traversal = TraversalStream::new(object);
            self.text.enter_sentence(self.sounded.end());
        }
        self.text.return_to(start, is_piece);
    }
}

#[cfg(test)]
mod test_suite {
    use domain::TextGranularity::Sentence;

    use super::super::text_place::{Received, ReceivedText, TextQuestion};
    use super::*;

    // Read the next text of an object, of which only some places fit in the phrase.
    fn read(course: &mut ReadingCourse<u8>, (start, end): (i32, i32), inside: Option<i32>) {
        course.text.ask(Sentence);
        let received = ReceivedText {
            text: "Some words. ",
            asked: start,
            start,
            end,
            is_trimmed: false,
            unit: Sentence,
        };
        let Received::Piece(piece) = course.text.receive(&received) else {
            panic!("nothing to say");
        };
        course.text.go_on(&piece, inside);
    }

    // What a notice left out is said again however many times, and what the voice cannot say, once.
    #[test]
    fn what_did_not_sound_is_asked_again() {
        let mut course = ReadingCourse::starting(1, Some(0), Sentence);
        read(&mut course, (0, 12), None);
        for end in [EndOfWait::LeftOut, EndOfWait::LeftOut, EndOfWait::Failed] {
            assert_eq!(course.note_end(end, 0), Heard::Again);
            assert_eq!(course.text.ask(Sentence), TextQuestion::At(0, Sentence));
        }
        read(&mut course, (0, 12), None);
        assert_eq!(course.note_end(EndOfWait::Failed, 0), Heard::NeverSaid);
        assert_eq!(course.text.ask(Sentence), TextQuestion::At(12, Sentence));
        // the next one has its own two times
        read(&mut course, (12, 24), None);
        assert_eq!(course.note_end(EndOfWait::Failed, 12), Heard::Again);
    }

    // Going back inside a long sentence asks its part, and never more than its end.
    #[test]
    fn a_reading_goes_back_inside_a_long_sentence() {
        let mut course = ReadingCourse::starting(1, Some(0), Sentence);
        read(&mut course, (0, 12), Some(4));
        assert_eq!(course.note_end(EndOfWait::Finished, 0), Heard::Sounded);
        read(&mut course, (4, 12), Some(4));
        assert_eq!(course.note_end(EndOfWait::Finished, 4), Heard::Sounded);
        course.go_back();
        assert_eq!(course.text.ask(Sentence), TextQuestion::Between(0..12));
    }

    // The paragraph before ended in a long sentence, and only its last part is asked again.
    #[test]
    fn a_reading_goes_back_to_the_last_part_of_a_paragraph() {
        let mut course = ReadingCourse::starting(1, Some(0), Sentence);
        read(&mut course, (0, 6_000), Some(4_000));
        assert_eq!(course.note_end(EndOfWait::Finished, 0), Heard::Sounded);
        read(&mut course, (4_000, 6_000), None);
        assert_eq!(course.note_end(EndOfWait::Finished, 4_000), Heard::Sounded);
        assert!(course.enter(2));
        read(&mut course, (0, 12), None);
        assert_eq!(course.note_end(EndOfWait::Finished, 0), Heard::Sounded);
        course.go_back();
        let last_part = TextQuestion::Between(4_000..6_000);
        assert_eq!(
            (*course.object(), course.text.ask(Sentence)),
            (1, last_part)
        );
    }

    // A part that was in the queue when a key came is asked again, with the same end.
    #[test]
    fn a_part_that_was_cut_is_not_lost() {
        let mut course = ReadingCourse::starting(1, Some(0), Sentence);
        read(&mut course, (0, 12), Some(4));
        read(&mut course, (4, 12), None);
        course.give_up(4);
        assert_eq!(course.text.ask(Sentence), TextQuestion::Between(4..12));
    }

    #[test]
    fn a_reading_does_not_go_around_in_circles() {
        let mut course = ReadingCourse::starting(1, Some(9), Sentence);
        assert!(course.enter(2));
        assert_eq!(*course.object(), 2);
        assert_eq!(course.text.ask(Sentence), TextQuestion::At(0, Sentence));
        assert!(!course.enter(1));
    }
}
