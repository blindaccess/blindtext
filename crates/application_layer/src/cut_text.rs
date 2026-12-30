//! Long texts that end with the notice that there is more.

use std::fmt::{self, Write as _};

use domain::{TextFixed, whole_words};

/// Writes as much of a text as fits, in whole words. If something of it is missing, the notice says
/// so. Numbers grow when they are written as words, so a text that was received whole may not fit.
///
/// # Errors
///
/// If the text cannot be written.
pub fn write_or_notice<const N: usize>(
    phrase: &mut TextFixed<N>,
    (text, is_cut): (&str, bool),
    notice: &str,
    write: impl Fn(&mut TextFixed<N>, &str) -> fmt::Result,
) -> fmt::Result {
    let mut part = text;
    loop {
        phrase.clear();
        write(phrase, part)?;
        if !phrase.trimmed() && (is_cut || part.len() < text.len()) {
            write!(phrase, ". {notice}")?;
        }
        let shorter = part.len() - part.len().div_ceil(8);
        if !phrase.trimmed() || shorter == 0 {
            return Ok(());
        }
        part = whole_words(&part[..part.floor_char_boundary(shorter)]);
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    // Whatever is missing, the notice is whole and comes after a whole word.
    #[test]
    fn a_text_that_does_not_fit_says_that_there_is_more() {
        let twice = |phrase: &mut TextFixed<40>, text: &str| write!(phrase, "{text}{text}");
        let said = |text: &str, is_cut| {
            let mut phrase = TextFixed::new();
            write_or_notice(&mut phrase, (text, is_cut), "More.", twice).unwrap();
            assert!(!phrase.trimmed());
            phrase.as_str().to_owned()
        };
        assert_eq!(said("uno dos", false), "uno dosuno dos");
        assert_eq!(said("uno dos", true), "uno dosuno dos. More.");
        assert_eq!(
            said("uno dos tres cuatro cinco", false),
            "uno dos tresuno dos tres. More."
        );
    }
}
