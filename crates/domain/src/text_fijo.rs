//! Fixed-size text for building phrases without allocating memory (f11.031).
//!
//! [`TextoFijo`] stores bytes in an array of the size the type fixes. It is written with
//! [`std::fmt::Write`], like a `String`, but never allocates: if the text does not fit, it copies
//! up to the last character boundary that fits, marks `recortado` and returns `Ok`. The truncation
//! is marked even if nothing fit. `clear` leaves the buffer empty and clears the mark.

use std::fmt;

/// Text buffer with fixed capacity of `N` bytes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TextFixed<const N: usize> {
    bytes: [u8; N],
    length: usize,
    trimmed: bool,
    /// Something was cut at the end, so what comes later would look joined to it.
    closed: bool,
}

impl<const N: usize> TextFixed<N> {
    /// Empty buffer, with no allocation or costly initialization.
    #[must_use]
    pub const fn new_item() -> Self {
        Self {
            bytes: [0; N],
            length: 0,
            trimmed: false,
            closed: false,
        }
    }

    /// The text written so far; what did not fit in the buffer is not here.
    ///
    /// The bytes are always a valid UTF-8 prefix: only whole strings or prefixes that end at a
    /// character boundary are copied.
    #[must_use]
    pub fn as_str(&self) -> &str {
        // The invariant holds when writing; if it were broken, empty is the only safe state.
        std::str::from_utf8(&self.bytes[..self.length]).unwrap_or_default()
    }

    /// Empties the buffer and forgets the truncation.
    pub fn clear(&mut self) {
        self.length = 0;
        self.trimmed = false;
        self.closed = false;
    }

    /// bytes escritos.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.length
    }

    /// `true` if nothing was written.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.length == 0
    }

    /// `true` if some of what was attempted did not fit.
    #[must_use]
    pub const fn trimmed(&self) -> bool {
        self.trimmed
    }

    /// Note that some of the text is missing, as when it comes from another one that was cut.
    pub const fn note_missing(&mut self) {
        self.trimmed = true;
    }

    /// Take out the last word of a text that did not fit, unless it is the only one. More can be
    /// written after it.
    pub fn drop_cut_word(&mut self) {
        if !self.trimmed {
            return;
        }
        self.length = whole_words(self.as_str()).len();
        self.closed = false;
    }
}

/// Ends a text that lacks something with a notice that says so. The word that was cut goes away, unless it is
/// the only one.
pub fn say_if_cut<const N: usize>(text: &mut TextFixed<N>, notice: &str) {
    if !text.trimmed {
        return;
    }
    let kept = text.as_str().trim_end();
    let room = N.saturating_sub(notice.len());
    let mut length = kept.len();
    if text.closed || length > room {
        length = whole_words(&kept[..kept.floor_char_boundary(room)]).len();
    }
    text.length = length;
    (text.closed, text.trimmed) = (false, false);
    let _ = fmt::Write::write_str(text, notice);
}

/// The start of a text up to its last whole word, or all of it if there is only one.
#[must_use]
pub fn whole_words(text: &str) -> &str {
    text.rfind(char::is_whitespace)
        .and_then(|end| text.get(..end))
        .map(str::trim_end)
        .filter(|kept| !kept.is_empty())
        .unwrap_or(text)
}

impl<const N: usize> Default for TextFixed<N> {
    fn default() -> Self {
        Self::new_item()
    }
}

impl<const N: usize> fmt::Write for TextFixed<N> {
    fn write_str(&mut self, spoken_text: &str) -> fmt::Result {
        if self.closed {
            return Ok(());
        }
        let free = N.saturating_sub(self.length);
        if spoken_text.len() <= free {
            self.bytes[self.length..self.length + spoken_text.len()]
                .copy_from_slice(spoken_text.as_bytes());
            self.length += spoken_text.len();
            return Ok(());
        }
        // Does not fit whole: it copies the longest prefix that ends at a character boundary
        let mut end_point = free.min(spoken_text.len());
        while !spoken_text.is_char_boundary(end_point) {
            end_point -= 1;
        }
        self.bytes[self.length..self.length + end_point]
            .copy_from_slice(&spoken_text.as_bytes()[..end_point]);
        self.length += end_point;
        self.trimmed = true;
        self.closed = true;
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use std::fmt::Write as _;

    use super::{TextFixed, say_if_cut};

    // Whatever is missing, the notice is whole, and there is something before it.
    #[test]
    fn a_text_that_lacks_something_says_so() {
        for (text, is_missing, expected) in [
            ("uno dos", false, "uno dos"),
            ("uno dos", true, "uno dos, more"),
            ("uno dos tres", true, "uno dos, more"),
            ("uno dos tres cuatro", false, "uno dos, more"),
            ("1234567890123456789", false, "1234567890, more"),
            ("ññññññññññ", false, "ñññññ, more"),
        ] {
            let mut phrase = TextFixed::<16>::new_item();
            phrase.write_str(text).unwrap();
            if is_missing {
                phrase.note_missing();
            }
            say_if_cut(&mut phrase, ", more");
            assert_eq!((phrase.as_str(), phrase.trimmed()), (expected, false));
        }
    }

    // What did not fit separated two numbers, and they do not become another one.
    #[test]
    fn nothing_is_joined_to_a_cut_text() {
        let mut text = TextFixed::<4>::new_item();
        text.write_str("123€").unwrap();
        text.write_str("4").unwrap();
        assert_eq!(text.as_str(), "123");
        text.clear();
        text.write_str("4").unwrap();
        assert_eq!(text.as_str(), "4");
    }

    #[test]
    fn a_text_that_does_not_fit_ends_in_a_whole_word() {
        for (written, kept) in [
            ("uno dos", "uno dos"),
            ("uno dos tres", "uno dos"),
            ("uno  dostres", "uno"),
            ("unodostres", "unodostr"),
            (" unodostres", " unodost"),
        ] {
            let mut text = TextFixed::<8>::new_item();
            text.write_str(written).unwrap();
            text.drop_cut_word();
            assert_eq!(text.as_str(), kept);
        }
    }

    #[test]
    fn writes_text_that_exactly_fits() {
        let mut spoken_text = TextFixed::<4>::new_item();
        spoken_text.write_str("año").unwrap();
        assert_eq!(spoken_text.as_str(), "año");
        assert_eq!(spoken_text.len(), 4);
        assert!(!spoken_text.trimmed());
        assert!(!spoken_text.is_empty());
    }

    #[test]
    fn copies_through_last_fitting_multibyte_character() {
        let mut spoken_text = TextFixed::<3>::new_item();
        spoken_text.write_str("año").unwrap();
        assert_eq!(spoken_text.as_str(), "añ");
        assert!(spoken_text.trimmed());
        // A two-byte character does not fit in the two bytes left
        let mut precise = TextFixed::<3>::new_item();
        precise.write_str("aé").unwrap();
        assert_eq!(precise.as_str(), "aé");
        assert!(!precise.trimmed());
    }

    #[test]
    fn marks_trim_even_when_nothing_fits() {
        let mut spoken_text = TextFixed::<1>::new_item();
        spoken_text.write_str("ñ").unwrap();
        assert_eq!(spoken_text.as_str(), "");
        assert!(spoken_text.is_empty());
        assert!(spoken_text.trimmed());
    }

    #[test]
    fn multiple_writes_and_clear_reset_marker() {
        let mut spoken_text = TextFixed::<6>::new_item();
        spoken_text.write_str("ab").unwrap();
        spoken_text.write_str("cde").unwrap();
        spoken_text.write_str("fg").unwrap();
        assert_eq!(spoken_text.as_str(), "abcdef");
        assert!(spoken_text.trimmed());
        spoken_text.clear();
        assert!(spoken_text.is_empty());
        assert!(!spoken_text.trimmed());
        spoken_text.write_str("ok").unwrap();
        assert_eq!(spoken_text.as_str(), "ok");
    }
}
