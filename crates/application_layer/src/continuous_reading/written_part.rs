//! A text that may be longer than a phrase is said by parts that end in a whole word.

use std::fmt;

use domain::{TextFixed, whole_words};
use messages::language::SessionLanguage;
use messages::write_text_profile;

/// How a text is written: its language, and whether it is code.
pub type Style = (SessionLanguage, bool);

/// Adds as much of a text as fits in the phrase, in whole words, and gives what was written: nothing
/// if the phrase was already full.
///
/// # Errors
///
/// The one of the phrase, which has room or is cut and never gives one.
pub fn write_part<'a, const N: usize>(
    phrase: &mut TextFixed<N>,
    text: &'a str,
    (language, programming): Style,
) -> Result<&'a str, fmt::Error> {
    let before = *phrase;
    let mut part = text;
    loop {
        *phrase = before;
        write_text_profile(phrase, part, language, programming)?;
        let half = whole_words(&part[..part.floor_char_boundary(part.len() / 2)]);
        if !phrase.trimmed() {
            return Ok(part);
        }
        if half.is_empty() {
            *phrase = before;
            return Ok(half);
        }
        part = half;
    }
}

#[cfg(test)]
mod test_suite {
    use std::fmt::Write as _;

    use super::*;

    const CAPACITY: usize = 2_048;

    // Numbers grow when they are written as words, so the part shrinks until it fits.
    #[test]
    fn a_part_always_fits_in_the_phrase() {
        let style = (SessionLanguage::Spanish, false);
        let mut phrase = TextFixed::<CAPACITY>::new();
        let short = "Una oración corta.";
        assert_eq!(write_part(&mut phrase, short, style), Ok(short));
        assert_eq!(phrase.as_str(), short);
        // what the phrase already has stays before it
        let numbers = "7654321 ".repeat(400);
        let part = write_part(&mut phrase, &numbers, style).unwrap();
        assert!(phrase.as_str().starts_with(short));
        assert!(!phrase.trimmed() && !part.is_empty() && part.len() < numbers.len());
        assert!(part.split(' ').all(|number| number == "7654321"));
        // nothing is taken as said when there is no room for it
        phrase.clear();
        let _ = phrase.write_str(&"a".repeat(CAPACITY));
        for text in ["10", "1", "ñandú"] {
            assert_eq!(write_part(&mut phrase, text, style), Ok(""));
            assert!(phrase.as_str().ends_with('a'));
        }
        let mut read = 0;
        while read < numbers.trim_end().len() {
            phrase.clear();
            let part = write_part(&mut phrase, &numbers[read..], style).unwrap();
            assert!(!phrase.trimmed() && !part.is_empty());
            assert!(numbers[read..].starts_with(part));
            read += part.len();
        }
    }
}
