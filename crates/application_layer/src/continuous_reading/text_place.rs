//! Where a reading is in the text of an object, and what to ask next.

use std::ops::Range;

use domain::{TextGranularity, whole_words};

/// Where the next text starts, and how much of a long sentence is left.
pub struct TextPlace {
    /// Nothing while only the application knows the place, which is the one of its cursor.
    next: Option<i32>,
    /// Sentences, or lines where the application does not provide them (f20.008).
    unit: TextGranularity,
    /// The end of a sentence that does not fit in a phrase and is being read by parts.
    rest: Option<i32>,
    /// The same end when the last text was asked, to ask it again after a pause.
    asked_rest: Option<i32>,
    /// The rest of a sentence failed once and was asked again.
    asked_again: bool,
    /// The end of the last sentence that was said by parts, to go back inside it.
    sentence_end: Option<i32>,
    /// The last sentence came without a separator, so its next character tells whether there is one.
    is_edge_unknown: bool,
}

/// What to ask the application.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextQuestion {
    Between(Range<i32>),
    AtCursor(TextGranularity),
    At(i32, TextGranularity),
}

/// What a reading does next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NextStep {
    Ask(TextGranularity),
    /// The text is over: its next one, or the next object if it had only one line.
    AfterText,
    NextObject,
    /// The application does not answer, so nobody knows whether there is more.
    Break,
}

/// A text as it came from the application.
#[derive(Clone, Copy, Debug)]
pub struct ReceivedText<'a> {
    pub text: &'a str,
    /// The place that was asked.
    pub asked: i32,
    pub start: i32,
    pub end: i32,
    /// It did not fit whole in the room of the reader.
    pub is_trimmed: bool,
    pub unit: TextGranularity,
}

/// What there is to say of a text.
#[derive(Clone, Copy, Debug)]
pub struct Piece<'a> {
    pub text: &'a str,
    start: i32,
    end: i32,
    /// Where the next text starts once this one is said whole.
    following: i32,
    is_cut: bool,
    is_edge_unknown: bool,
}

/// What came of a text.
#[derive(Clone, Copy, Debug)]
pub enum Received<'a> {
    Piece(Piece<'a>),
    Nothing(NextStep),
}

impl Piece<'_> {
    /// Tells whether nothing is left to say after writing these bytes of it.
    #[must_use]
    pub const fn is_whole(&self, written: usize) -> bool {
        !self.is_cut && written >= self.text.len()
    }
}

// Tell whether a sentence may have left its separator out. Some languages have none between sentences.
fn lacks_separator(text: &str, granularity: TextGranularity) -> bool {
    !text.ends_with(char::is_whitespace) && granularity != TextGranularity::Line
}

impl TextPlace {
    pub(super) const fn starting(cursor: Option<i32>, unit: TextGranularity) -> Self {
        Self {
            next: cursor,
            unit,
            rest: None,
            asked_rest: None,
            asked_again: false,
            sentence_end: None,
            is_edge_unknown: false,
        }
    }

    /// The unit of the next text.
    #[must_use]
    pub const fn unit(&self) -> TextGranularity {
        if self.is_edge_unknown {
            return TextGranularity::Character;
        }
        self.unit
    }

    /// Goes on by sentences, or by lines as code is read.
    pub const fn read_by(&mut self, unit: TextGranularity) {
        self.unit = unit;
    }

    /// Gives the next question: the rest of a long sentence, or a new text.
    pub const fn ask(&mut self, unit: TextGranularity) -> TextQuestion {
        self.asked_rest = self.rest;
        match (self.next, self.rest) {
            (Some(start), Some(end)) => TextQuestion::Between(start..end),
            (None, _) => TextQuestion::AtCursor(unit),
            (Some(place), None) => TextQuestion::At(place, unit),
        }
    }

    /// Takes a text that came, and says what there is in it to say.
    pub fn receive<'a>(&mut self, received: &ReceivedText<'a>) -> Received<'a> {
        self.asked_again = false;
        let place = self.next.unwrap_or(received.asked);
        self.next = Some(place);
        if received.unit == TextGranularity::Character && self.is_edge_unknown {
            return Received::Nothing(self.cross_edge(received, place));
        }
        let end = self.rest.unwrap_or(received.end);
        let line = received.text.trim_end_matches(['\n', '\r']);
        if received.unit == TextGranularity::Character || line.is_empty() || received.end <= place {
            return Received::Nothing(self.after_empty(received.unit, place, received.end));
        }
        let is_cut = received.is_trimmed || received.end < end;
        Received::Piece(Piece {
            text: if is_cut { whole_words(line) } else { line },
            start: received.start,
            end,
            following: end.max(place.saturating_add(1)),
            is_cut,
            is_edge_unknown: lacks_separator(received.text, received.unit),
        })
    }

    /// Goes on after a piece, or inside it if only these places of it were written.
    pub fn go_on(&mut self, piece: &Piece<'_>, inside: Option<i32>) {
        if let Some(places) = inside {
            self.advance(piece.start.saturating_add(places), Some(piece.end));
        } else {
            self.advance(piece.following, None);
            self.is_edge_unknown = piece.is_edge_unknown;
        }
    }

    // The character after a sentence came: only a separator is skipped.
    fn cross_edge(&mut self, received: &ReceivedText<'_>, place: i32) -> NextStep {
        self.is_edge_unknown = false;
        if received.text.is_empty() || received.end <= place {
            return self.after_empty(received.unit, place, received.end);
        }
        if received.text.chars().all(char::is_whitespace) {
            self.next = Some(received.end);
        }
        NextStep::Ask(self.unit)
    }

    // Go on inside a long sentence, or after the end of one that was said whole.
    fn advance(&mut self, next: i32, end: Option<i32>) {
        self.next = Some(next);
        self.is_edge_unknown = false;
        self.rest = end;
        self.sentence_end = end.or(self.sentence_end);
    }

    // After an empty text, decide between a blank line and the end.
    fn after_empty(&mut self, unit: TextGranularity, place: i32, end: i32) -> NextStep {
        // nothing more comes from a sentence that was read by parts
        if let Some(end) = self.rest.take() {
            self.next = Some(end);
            return NextStep::AfterText;
        }
        if unit == TextGranularity::Sentence {
            // an empty sentence: the line decides between a blank line and the end
            self.unit = TextGranularity::Line;
            return NextStep::Ask(self.unit);
        }
        if end <= place {
            // The character at the boundary distinguishes an empty line from the end.
            return if unit == TextGranularity::Line && end == place {
                NextStep::Ask(TextGranularity::Character)
            } else {
                NextStep::NextObject
            };
        }
        let Some(following) = place.checked_add(1) else {
            return NextStep::NextObject;
        };
        self.next = Some(end.max(following));
        NextStep::Ask(self.unit)
    }

    /// Decides what to do without the text that was asked: a sentence falls back to its line, and an
    /// object whose next character does not come is over, if the application answered.
    pub fn fail(
        &mut self,
        unit: TextGranularity,
        cursor: Option<i32>,
        has_answered: bool,
    ) -> NextStep {
        if std::mem::take(&mut self.is_edge_unknown) {
            // most sentences leave out a separator, and the next one is asked after it
            self.next = self.next.map(|place| place.saturating_add(1));
            return NextStep::Ask(self.unit);
        }
        if self.rest.is_some() {
            // The rest of a sentence is asked once more, and is never skipped in silence.
            return if std::mem::replace(&mut self.asked_again, true) {
                NextStep::Break
            } else {
                NextStep::Ask(self.unit)
            };
        }
        if self.next.is_none() {
            // Only without the place of the cursor the reading starts at the beginning.
            self.next = Some(cursor.unwrap_or(0));
            if cursor.is_some() {
                self.unit = TextGranularity::Line;
            }
            return NextStep::Ask(self.unit);
        }
        match unit {
            TextGranularity::Sentence => {
                self.unit = TextGranularity::Line;
                NextStep::Ask(self.unit)
            }
            TextGranularity::Character if has_answered => NextStep::NextObject,
            _ => NextStep::Break,
        }
    }

    /// Tells whether a line was said whole, which is all the text of an object of one line. A sentence
    /// is not, because the line may have more.
    #[must_use]
    pub fn is_after_a_line(&self) -> bool {
        self.unit == TextGranularity::Line && self.rest.is_none()
    }

    // Start at the beginning of the text of another object.
    pub(super) const fn enter_object(&mut self) {
        self.next = Some(0);
        self.is_edge_unknown = false;
    }

    // Say again the last text, which started here and has not sounded.
    pub(super) fn repeat_from(&mut self, start: i32) {
        self.advance(start, self.asked_rest);
    }

    // Go back to a place, which may be inside the last long sentence.
    pub(super) fn return_to(&mut self, start: i32, is_piece: bool) {
        self.next = Some(start);
        self.is_edge_unknown = false;
        self.rest = self.sentence_end.filter(|_| is_piece);
    }

    // Take the end of a long sentence of another object, before going back to it.
    pub(super) fn enter_sentence(&mut self, end: Option<i32>) {
        self.sentence_end = end.or(self.sentence_end);
    }

    // The end of the long sentence of which the last text that was asked is a part.
    pub(super) const fn end_of_part(&self) -> Option<i32> {
        self.asked_rest
    }
}

#[cfg(test)]
#[path = "text_place/test_suite.rs"]
mod test_suite;
