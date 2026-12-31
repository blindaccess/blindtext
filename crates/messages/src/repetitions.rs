//! Writes consecutive repeated spans without reserving memory.

use crate::lexicon::name_symbol;
use crate::numbers::write_cardinal;
use std::fmt::{self, Write};

use domain::PunctuationLevel;
/// Writes a description of the consecutive spans that reach the threshold.
///
/// Short spans are kept literally. Known symbols that the selected level suppresses are omitted;
/// the other spans are named and their length is stated.
///
/// # Errors
///
/// Returns the writer's error if it cannot complete the output.
pub fn write_repetitions(
    spoken_text: &str,
    threshold: usize,
    tier: PunctuationLevel,
    destination: &mut impl Write,
) -> fmt::Result {
    if threshold < 2 {
        return destination.write_str(spoken_text);
    }

    let mut characters = spoken_text.chars().peekable();
    let mut output = SpanWriter::new(destination);
    while let Some(character) = characters.next() {
        let mut quantity = 1usize;
        while characters.next_if_eq(&character).is_some() {
            quantity += 1;
        }
        if quantity < threshold {
            output.write_literal(character, quantity)?;
        } else {
            output.write_span(character, quantity, tier)?;
        }
    }
    Ok(())
}

/// Writes the spans and remembers which separation the next one needs.
struct SpanWriter<'a, W> {
    destination: &'a mut W,
    there_is_output: bool,
    separate_literal: bool,
    last_is_space: bool,
}

impl<'a, W: Write> SpanWriter<'a, W> {
    const fn new(destination: &'a mut W) -> Self {
        Self {
            destination,
            there_is_output: false,
            separate_literal: false,
            last_is_space: false,
        }
    }

    /// Writes a short span as it is.
    fn write_literal(&mut self, character: char, quantity: usize) -> fmt::Result {
        for _ in 0..quantity {
            if self.separate_literal && !character.is_whitespace() {
                self.destination.write_char(' ')?;
            }
            self.destination.write_char(character)?;
            self.there_is_output = true;
            self.separate_literal = false;
            self.last_is_space = character.is_whitespace();
        }
        Ok(())
    }

    /// Names a long span, or omits it if the level suppresses its symbol.
    fn write_span(
        &mut self,
        character: char,
        quantity: usize,
        tier: PunctuationLevel,
    ) -> fmt::Result {
        if let Some(name) = name_space(character).or_else(|| name_symbol(character, tier)) {
            return self.write_phrase(name, quantity);
        }
        if is_symbol_known(character) {
            // Omitting a sign must not join the words it separated.
            self.separate_literal |= self.there_is_output && !self.last_is_space;
            return Ok(());
        }
        self.write_phrase(character.encode_utf8(&mut [0; 4]), quantity)
    }

    /// Writes the name of a span and how many times it is repeated.
    fn write_phrase(&mut self, name: &str, quantity: usize) -> fmt::Result {
        if self.there_is_output && !self.last_is_space {
            self.destination.write_char(' ')?;
        }
        write_repetition_name(name, quantity, self.destination)?;
        self.there_is_output = true;
        self.separate_literal = true;
        self.last_is_space = false;
        Ok(())
    }
}

fn name_space(character: char) -> Option<&'static str> {
    match character {
        ' ' => Some("espacio"),
        '\t' => Some("tabulación"),
        '\n' | '\r' => Some("salto de línea"),
        _ => None,
    }
}

/// Writes the same description for an already-resolved name, without outer separators.
///
/// # Errors
/// Propagates the destination's errors.
pub(crate) fn write_repetition_name(
    object_name: &str,
    quantity: usize,
    destination: &mut impl Write,
) -> fmt::Result {
    destination.write_str(object_name)?;
    destination.write_str(" repetido ")?;
    write_quantity(quantity, destination)?;
    destination.write_str(" veces")
}

fn write_quantity(quantity: usize, destination: &mut impl Write) -> fmt::Result {
    match i64::try_from(quantity) {
        Ok(quantity) => write_cardinal(quantity, destination),
        Err(_) => write!(destination, "{quantity}"),
    }
}

fn is_symbol_known(character: char) -> bool {
    [
        PunctuationLevel::Several,
        PunctuationLevel::TheMajority,
        PunctuationLevel::Everyone,
    ]
    .into_iter()
    .any(|tier| name_symbol(character, tier).is_some())
}

#[cfg(test)]
mod test_suite {
    #![allow(clippy::unwrap_used)]

    use super::write_repetitions;
    use std::fmt::{self, Write};

    use domain::PunctuationLevel;
    #[test]
    fn transforms_unicode_spans_and_preserves_prefixes_and_suffixes() {
        let mut output_result = String::new();
        write_repetitions(
            "hola ñññ fin",
            3,
            PunctuationLevel::Everyone,
            &mut output_result,
        )
        .unwrap();
        assert_eq!(output_result, "hola ñ repetido tres veces fin");

        let mut suffix = String::new();
        write_repetitions("aaaX", 3, PunctuationLevel::Everyone, &mut suffix).unwrap();
        assert_eq!(suffix, "a repetido tres veces X");
    }

    #[test]
    fn formats_segments_and_names_punctuation_by_level() {
        let mut output_result = String::new();
        write_repetitions("aa!!!bb", 2, PunctuationLevel::Several, &mut output_result).unwrap();
        assert_eq!(
            output_result,
            "a repetido dos veces exclamación repetido tres veces b repetido dos veces"
        );

        let mut without_signs = String::new();
        write_repetitions(
            "!!!",
            2,
            PunctuationLevel::NothingSelected,
            &mut without_signs,
        )
        .unwrap();
        assert_eq!(without_signs, "");
    }

    #[test]
    fn names_spaces_tabs_and_newlines() {
        let mut output_result = String::new();
        write_repetitions(
            "a  b\t\tc\n\n",
            2,
            PunctuationLevel::Everyone,
            &mut output_result,
        )
        .unwrap();
        assert_eq!(
            output_result,
            "a espacio repetido dos veces b tabulación repetido dos veces c salto de línea repetido dos veces"
        );
    }

    #[test]
    fn threshold_below_two_leaves_text_unchanged() {
        let mut output_result = String::new();
        write_repetitions("ññ!!", 1, PunctuationLevel::Everyone, &mut output_result).unwrap();
        assert_eq!(output_result, "ññ!!");
    }

    struct WriterFailed;

    impl Write for WriterFailed {
        fn write_str(&mut self, _: &str) -> fmt::Result {
            Err(fmt::Error)
        }
    }

    #[test]
    fn propagates_writer_error() {
        assert!(
            write_repetitions("aaa", 2, PunctuationLevel::Everyone, &mut WriterFailed).is_err()
        );
        assert!(
            write_repetitions("literal", 2, PunctuationLevel::Everyone, &mut WriterFailed).is_err()
        );
    }
    #[test]
    fn skipping_repeated_signs_preserves_word_boundary() {
        let mut output_result = String::new();
        write_repetitions(
            "a!!!b",
            3,
            PunctuationLevel::NothingSelected,
            &mut output_result,
        )
        .unwrap();
        assert_eq!(output_result, "a b");
    }
}
