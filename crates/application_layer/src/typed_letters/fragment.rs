//! The word or the sentence that a letter ends, read from the text of the application.

use std::time::{Duration, Instant};

use domain::{EchoMode, ObjectAddress, ObjectId, TextGranularity};

use super::ConfirmedLetter;

/// How long a question waits for a place among those in flight.
const LONGEST_WAIT: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unit {
    Word,
    Sentence,
}

impl Unit {
    // The unit that this letter ends, if the user wants to hear it.
    fn ended_by(mode: EchoMode, letter: char) -> Option<Self> {
        match mode {
            EchoMode::Word if separates_words(letter) => Some(Self::Word),
            EchoMode::Sentence if letter.is_whitespace() => Some(Self::Sentence),
            _ => None,
        }
    }

    // Tell whether the last letter before the separator ends the unit.
    fn ends_in(self, letter: char) -> bool {
        match self {
            Self::Word => !separates_words(letter),
            Self::Sentence => matches!(letter, '.' | '!' | '?' | '…'),
        }
    }
}

fn separates_words(letter: char) -> bool {
    letter.is_whitespace() || matches!(letter, '.' | ',' | ';' | ':' | '!' | '?' | '…')
}

/// What has to be asked to say a word or a sentence.
#[derive(Clone, Copy, Debug)]
pub struct FragmentQuestion {
    /// The object that had the focus.
    pub focus: ObjectId,
    /// Whose text it is, which may be a paragraph inside the focus.
    pub source: ObjectAddress,
    pub cause: u32,
    /// The place of the last letter before the separator.
    pub place: i32,
    /// The place after the last separator that came behind the piece.
    end: i32,
    unit: Unit,
    /// Until when the question can still be sent, if it has not been sent yet.
    unsent: Option<Instant>,
}

impl FragmentQuestion {
    /// The question for the piece that this letter ends. `focus` gives the object that has the focus,
    /// while its text can be said.
    pub fn after(
        mode: EchoMode,
        letter: &ConfirmedLetter,
        now: Instant,
        focus: impl FnOnce() -> Option<ObjectId>,
    ) -> Option<Self> {
        let unit = Unit::ended_by(mode, letter.character)?;
        let place = letter.place.checked_sub(1).filter(|place| *place >= 0)?;
        Some(Self {
            focus: focus()?,
            source: letter.source,
            cause: letter.cause,
            place,
            end: letter.place.saturating_add(1),
            unit,
            unsent: Some(now + LONGEST_WAIT),
        })
    }

    /// Takes a separator that comes right behind the ones of this question, and tells whether it does: the
    /// space after a comma ends the same word, which is still on its way.
    pub fn takes(&mut self, next: &Self) -> bool {
        let is_behind = self.source == next.source && self.end.checked_sub(1) == Some(next.place);
        if is_behind {
            self.end = next.end;
        }
        is_behind
    }

    /// The piece of text to ask for.
    #[must_use]
    pub const fn granularity(&self) -> TextGranularity {
        match self.unit {
            Unit::Word => TextGranularity::Word,
            Unit::Sentence => TextGranularity::Sentence,
        }
    }

    /// Tells whether the question has not been sent yet.
    #[must_use]
    pub const fn is_unsent(&self) -> bool {
        self.unsent.is_some()
    }

    /// The question is on its way.
    pub const fn note_sent(&mut self) {
        self.unsent = None;
    }

    /// Tells whether a question without room can be tried again.
    #[must_use]
    pub fn can_wait(&self, now: Instant) -> bool {
        self.unsent.is_some_and(|until| now < until)
    }

    /// The part of the answer that ends in the letter that was asked, if it is a whole piece. `range` is
    /// where the answer is in the text, and `places_of` how many places the application gives to a letter.
    pub fn read<'a>(
        &self,
        answer: &'a str,
        range: (i32, i32),
        places_of: impl Fn(&str) -> usize,
    ) -> Option<&'a str> {
        let (start, end) = range;
        if start < 0 || !(start..end).contains(&self.place) {
            return None;
        }
        let asked = usize::try_from(self.place - start).ok()?;
        // an application may count some letters as two places, and then the asked one is the second
        let mut place = 0;
        let (byte, letter) = answer.char_indices().find(|(byte, letter)| {
            place += places_of(&answer[*byte..byte + letter.len_utf8()]);
            place > asked
        })?;
        // it ends right before the separator
        if place != asked + 1 || !self.unit.ends_in(letter) {
            return None;
        }
        let piece = answer.get(..byte + letter.len_utf8())?.trim();
        piece.chars().any(char::is_alphanumeric).then_some(piece)
    }
}

#[cfg(test)]
mod test_suite {
    use domain::ReferenceObject;

    use super::*;

    // The question after a separator in this place of a field.
    fn question(
        mode: EchoMode,
        path: &str,
        (character, place): (char, i32),
    ) -> Option<FragmentQuestion> {
        let source = ReferenceObject {
            sender: ":1.7",
            path,
        };
        let now = Instant::now();
        let letter = ConfirmedLetter {
            character,
            cause: 1,
            hour: now,
            place,
            source: ObjectAddress::from_reference(source).unwrap(),
        };
        FragmentQuestion::after(mode, &letter, now, || ObjectId::new(1))
    }

    // What is said of an answer to the question for the letter in this place.
    fn read(
        mode: EchoMode,
        answer: &str,
        range: (i32, i32),
        place: i32,
        places_of: fn(&str) -> usize,
    ) -> Option<&str> {
        let question = question(mode, "/field", (' ', place + 1)).unwrap();
        question.read(answer, range, places_of)
    }

    // An application that counts letters.
    fn one_place(text: &str) -> usize {
        text.chars().count()
    }

    // A letter that takes two places does not move the end of the sentence.
    #[test]
    fn a_sentence_with_an_emoji_is_read_whole() {
        let two_places: fn(&str) -> usize = |text| text.encode_utf16().count();
        for (range, place, places_of) in [((0, 8), 6, two_places), ((0, 7), 5, one_place)] {
            let said = read(EchoMode::Sentence, "Hola😀. ", range, place, places_of);
            assert_eq!(said, Some("Hola😀."));
        }
    }

    // The last letter of a word may take two places too.
    #[test]
    fn a_word_that_ends_in_a_wide_letter_is_read_whole() {
        let two_places: fn(&str) -> usize = |text| text.encode_utf16().count();
        for (range, place, places_of) in [((0, 4), 2, two_places), ((0, 3), 1, one_place)] {
            let said = read(EchoMode::Word, "a𐐀 ", range, place, places_of);
            assert_eq!(said, Some("a𐐀"));
        }
    }

    #[test]
    fn short_word_is_measured_in_offsets_not_bytes() {
        let word = |answer, range, place| read(EchoMode::Word, answer, range, place, one_place);
        assert_eq!(word("niño siguiente", (10, 24), 13), Some("niño"));
        assert_eq!(word("niño ", (10, 15), 14), None);
        // the answer is about another place
        assert_eq!(word("niño ", (10, 15), 15), None);
    }

    #[test]
    fn sentence_requires_punctuation_before_space() {
        let sentence = |place| {
            read(
                EchoMode::Sentence,
                "¿Sí? Después.",
                (0, 13),
                place,
                one_place,
            )
        };
        assert_eq!(sentence(3), Some("¿Sí?"));
        assert_eq!(sentence(7), None);
    }

    // The comma of "hola, " asks for the word, and its space must not leave it without an answer.
    #[test]
    fn separators_in_a_row_keep_the_same_word() {
        let at = |path, place| question(EchoMode::Word, path, (' ', place)).unwrap();
        let mut word = question(EchoMode::Word, "/field", (',', 4)).unwrap();
        assert_eq!(word.place, 3);
        assert!(!word.takes(&at("/field", 9)) && !word.takes(&at("/other", 5)));
        assert!(word.takes(&at("/field", 5)) && word.takes(&at("/field", 6)));
        assert!(!word.takes(&at("/field", 5)));
    }

    // Only a letter that ends a piece asks for it, and not at the beginning of the text.
    #[test]
    fn only_the_end_of_a_piece_asks_for_it() {
        for (mode, letter, place, asks) in [
            (EchoMode::Word, ',', 4, true),
            (EchoMode::Word, 'a', 4, false),
            (EchoMode::Word, ' ', 0, false),
            (EchoMode::Sentence, '.', 4, false),
            (EchoMode::Sentence, '\n', 4, true),
            (EchoMode::ConfirmedItem, ' ', 4, false),
        ] {
            let asked = question(mode, "/field", (letter, place));
            assert_eq!(asked.is_some(), asks, "{letter:?} {place}");
        }
    }

    // Without room it is tried again for a while.
    #[test]
    fn a_question_without_room_does_not_wait_for_ever() {
        let mut word = question(EchoMode::Word, "/field", (' ', 4)).unwrap();
        let now = Instant::now();
        assert!(word.is_unsent() && word.can_wait(now));
        assert!(!word.can_wait(now + LONGEST_WAIT));
        word.note_sent();
        assert!(!word.is_unsent());
    }
}
