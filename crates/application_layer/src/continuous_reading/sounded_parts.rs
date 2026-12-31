//! The parts of a reading that sounded, to go back to them.

use std::collections::VecDeque;

/// Objects to which the reading can go back.
const SOUNDED_OBJECTS: usize = 16;

/// Pieces of a long sentence to which the reading can go back.
const SOUNDED_PIECES: usize = 64;

/// The place of the last part that sounded in each object, with the newest at the end.
pub(super) struct SoundedParts<O> {
    objects: VecDeque<(O, i32)>,
    /// Where the sentence of the last part of each object ends, if it was read by pieces.
    ends: VecDeque<Option<i32>>,
    /// Where the pieces of a long sentence start, up to the part that sounds, which is one of them
    /// or comes right after them.
    pieces: VecDeque<i32>,
    inside_sentence: bool,
}

impl<O: Copy + Eq> SoundedParts<O> {
    // Start where the reading starts, before anything sounds.
    pub(super) fn starting(object: O, start: i32) -> Self {
        let mut objects = VecDeque::with_capacity(SOUNDED_OBJECTS);
        objects.push_back((object, start));
        let mut ends = VecDeque::with_capacity(SOUNDED_OBJECTS);
        ends.push_back(None);
        Self {
            objects,
            ends,
            pieces: VecDeque::new(),
            inside_sentence: false,
        }
    }

    // Keep one place for each object, and those of the pieces of the last long sentence. A piece comes
    // with the end of its sentence.
    pub(super) fn note(&mut self, object: O, start: i32, end: Option<i32>) {
        let is_piece = end.is_some();
        let was_piece = std::mem::replace(&mut self.inside_sentence, is_piece);
        let previous = match self.objects.back_mut() {
            Some((last, place)) if *last == object => Some(std::mem::replace(place, start)),
            _ => {
                if self.objects.len() == SOUNDED_OBJECTS {
                    self.objects.pop_front();
                    self.ends.pop_front();
                }
                self.objects.push_back((object, start));
                self.ends.push_back(None);
                None
            }
        };
        if let Some(last) = self.ends.back_mut() {
            *last = end;
        }
        match previous.filter(|_| is_piece || was_piece) {
            Some(previous) if previous < start => {
                if self.pieces.len() == SOUNDED_PIECES {
                    self.pieces.pop_front();
                }
                self.pieces.push_back(previous);
            }
            // The same piece sounds again.
            Some(_) => {}
            None => self.pieces.clear(),
        }
    }

    // Give the part before the one that sounds, and whether it is a piece of the same sentence.
    pub(super) fn step_back(&mut self) -> Option<(O, i32, bool)> {
        let (_, start) = self.objects.back_mut()?;
        let piece = self.pieces.pop_back();
        self.inside_sentence = piece.is_some();
        if let Some(piece) = piece {
            *start = piece;
        } else if *start > 0 {
            // One place before the part that sounds belongs to the part before it.
            *start -= 1;
        } else if self.objects.len() > 1 {
            // The part opens its object, so return to the last part of the one before.
            self.objects.pop_back();
            self.ends.pop_back();
            self.inside_sentence = self.end().is_some();
        }
        let (object, start) = self.objects.back().copied()?;
        Some((object, start, self.inside_sentence))
    }

    // The end of the sentence of the last part of the object, if that part is a piece of it.
    pub(super) fn end(&self) -> Option<i32> {
        self.ends.back().copied().flatten()
    }
}

#[cfg(test)]
mod test_suite {
    use super::{SOUNDED_OBJECTS, SoundedParts};

    // Going back crosses the start of a paragraph to the last part of the one before.
    #[test]
    fn going_back_crosses_the_start_of_an_object() {
        let mut parts = SoundedParts::starting(1, 12);
        parts.note(1, 0, None);
        parts.note(1, 30, None);
        parts.note(2, 0, None);
        assert_eq!(parts.step_back(), Some((1, 30, false)));
        assert_eq!(parts.step_back(), Some((1, 29, false)));
        parts.note(1, 0, None);
        assert_eq!(parts.step_back(), Some((1, 0, false)));
    }

    // A long sentence goes back piece by piece, and then to the sentence before it.
    #[test]
    fn going_back_follows_the_pieces_of_a_long_sentence() {
        let mut parts = SoundedParts::starting(1, 0);
        parts.note(1, 0, None);
        for (start, is_piece) in [(20, false), (4_000, true), (8_000, true)] {
            parts.note(1, start, is_piece.then_some(9_000));
        }
        assert_eq!(parts.step_back(), Some((1, 4_000, true)));
        // the piece sounds again, and the reading goes on
        parts.note(1, 4_000, Some(9_000));
        parts.note(1, 8_000, Some(9_000));
        assert_eq!(parts.step_back(), Some((1, 4_000, true)));
        assert_eq!(parts.step_back(), Some((1, 20, true)));
        assert_eq!(parts.step_back(), Some((1, 19, false)));
    }

    // The sentence after a long one goes back to its last piece, and the next one does not.
    #[test]
    fn going_back_enters_a_long_sentence_by_its_end() {
        let mut parts = SoundedParts::starting(1, 0);
        for (start, is_piece) in [(20, false), (4_000, true), (8_000, true), (8_600, false)] {
            parts.note(1, start, is_piece.then_some(9_000));
        }
        assert_eq!(parts.step_back(), Some((1, 8_000, true)));
        parts.note(1, 8_000, Some(9_000));
        parts.note(1, 8_600, None);
        parts.note(1, 8_620, None);
        assert_eq!(parts.step_back(), Some((1, 8_619, false)));
        parts.note(2, 0, None);
        assert_eq!(parts.step_back(), Some((1, 8_619, false)));
    }

    // The object before ended in a long sentence, of which only the last piece is given again.
    #[test]
    fn going_back_to_an_object_enters_its_last_piece() {
        let mut parts = SoundedParts::starting(1, 0);
        parts.note(1, 0, None);
        parts.note(1, 4_000, Some(6_000));
        parts.note(2, 0, None);
        assert_eq!(parts.step_back(), Some((1, 4_000, true)));
        assert_eq!(parts.end(), Some(6_000));
        assert_eq!(parts.step_back(), Some((1, 3_999, false)));
    }

    // A long reading keeps its most recent objects.
    #[test]
    fn a_long_reading_keeps_its_recent_objects() {
        let mut parts = SoundedParts::starting(0, 0);
        for number in 1..=SOUNDED_OBJECTS + 5 {
            parts.note(number, 0, None);
        }
        assert_eq!(parts.objects.len(), SOUNDED_OBJECTS);
        assert_eq!(parts.step_back(), Some((SOUNDED_OBJECTS + 4, 0, false)));
    }
}
