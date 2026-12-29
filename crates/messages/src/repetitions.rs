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

    let mut spans = spoken_text.chars().peekable();
    let mut there_is_output = false;
    let mut separate_literal = false;
    let mut last_is_space = false;
    while let Some(character) = spans.next() {
        let mut quantity = 1usize;
        while spans.peek() == Some(&character) {
            spans.next();
            quantity += 1;
        }

        if quantity < threshold {
            write_literal(
                character,
                quantity,
                destination,
                &mut there_is_output,
                &mut separate_literal,
                &mut last_is_space,
            )?;
            continue;
        }

        if let Some(object_name) = name_space(character) {
            write_phrase_repetition(
                object_name,
                quantity,
                destination,
                &mut there_is_output,
                &mut separate_literal,
                &mut last_is_space,
            )?;
        } else if let Some(object_name) = name_symbol(character, tier) {
            write_phrase_repetition(
                object_name,
                quantity,
                destination,
                &mut there_is_output,
                &mut separate_literal,
                &mut last_is_space,
            )?;
        } else if !is_symbol_known(character) {
            let mut object_name = [0; 4];
            let object_name = character.encode_utf8(&mut object_name);
            write_phrase_repetition(
                object_name,
                quantity,
                destination,
                &mut there_is_output,
                &mut separate_literal,
                &mut last_is_space,
            )?;
        } else {
            // Omitting a sign must not join the words it separated.
            separate_literal |= there_is_output && !last_is_space;
        }
    }

    Ok(())
}

fn name_space(character: char) -> Option<&'static str> {
    match character {
        ' ' => Some("espacio"),
        '\t' => Some("tabulación"),
        '\n' | '\r' => Some("salto de línea"),
        _ => None,
    }
}

fn write_literal(
    character: char,
    quantity: usize,
    destination: &mut impl Write,
    there_is_output: &mut bool,
    separate_literal: &mut bool,
    last_is_space: &mut bool,
) -> fmt::Result {
    for _ in 0..quantity {
        if *separate_literal && !character.is_whitespace() {
            destination.write_char(' ')?;
        }
        destination.write_char(character)?;
        *there_is_output = true;
        *separate_literal = false;
        *last_is_space = character.is_whitespace();
    }
    Ok(())
}

fn write_phrase_repetition(
    object_name: &str,
    quantity: usize,
    destination: &mut impl Write,
    there_is_output: &mut bool,
    separate_literal: &mut bool,
    last_is_space: &mut bool,
) -> fmt::Result {
    if *there_is_output && !*last_is_space {
        destination.write_char(' ')?;
    }
    write_repetition_name(object_name, quantity, destination)?;
    *there_is_output = true;
    *separate_literal = true;
    *last_is_space = false;
    Ok(())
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
