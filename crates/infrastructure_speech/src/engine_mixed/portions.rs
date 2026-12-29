//! The text of the order that sounds, in portions whose phonemes fit in their place.

use crate::phonemes::LIMIT_TEXT;

/// A text that is read whole, or by portions if its phonemes do not fit at once.
pub(super) struct Portions {
    text: String,
    start: usize,
    end: usize,
}

impl Portions {
    /// Reserves the longest text of an order.
    pub(super) fn new() -> Self {
        Self {
            text: String::with_capacity(LIMIT_TEXT),
            start: 0,
            end: 0,
        }
    }

    /// Begins another text, with all of it in one portion.
    pub(super) fn begin(&mut self, text: &str) {
        self.text.clear();
        self.text.push_str(text);
        (self.start, self.end) = (0, text.len());
    }

    /// The portion that is being read.
    pub(super) fn current(&self) -> &str {
        self.text.get(self.start..self.end).unwrap_or_default()
    }

    /// Whether this portion is the beginning of the text.
    pub(super) const fn is_first(&self) -> bool {
        self.start == 0
    }

    /// Leaves half of the portion for later, between two words if it can. Tells whether it could.
    pub(super) fn halve(&mut self) -> bool {
        let portion = self.current();
        let half = &portion[..portion.floor_char_boundary(portion.len() / 2)];
        let words = half.trim_end_matches(|letter: char| !letter.is_whitespace());
        let kept = if words.trim().is_empty() { half } else { words };
        let length = kept.len();
        self.end = self.start + length;
        length > 0
    }

    /// Goes on to what was left, if there is something to say in it.
    pub(super) fn advance(&mut self) -> bool {
        (self.start, self.end) = (self.end, self.text.len());
        !self.current().trim().is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::Portions;

    // Every word is read once and in its order, however many times the text is cut.
    #[test]
    fn a_text_in_portions_is_read_whole() {
        for text in ["uno dos tres cuatro final", "123456789", "🦀🦀🦀"] {
            let mut portions = Portions::new();
            portions.begin(text);
            assert!(portions.is_first() && portions.halve());
            let mut read = portions.current().to_owned();
            while portions.advance() {
                assert!(!portions.is_first());
                while portions.current().len() > 8 && portions.halve() {}
                read.push_str(portions.current());
            }
            assert_eq!(read, text);
        }
    }

    // What cannot be cut any more has failed, and no portion is empty.
    #[test]
    fn a_letter_is_not_cut() {
        let mut portions = Portions::new();
        portions.begin("á");
        assert!(!portions.halve());
        assert!(!portions.advance() || portions.current() == "á");
    }
}
