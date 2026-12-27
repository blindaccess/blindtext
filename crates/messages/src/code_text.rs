//! Speak code with literal punctuation and separated identifier parts.

use std::fmt::{self, Write};

use domain::{PunctuationLevel, partitions_identifier};

use crate::{language::SessionLanguage, lexicon::symbol_name};

/// Write ordinary or programming text with the selected presentation.
/// # Errors
/// Returns the destination writer's error.
pub fn write_text_profile(
    destination: &mut impl Write,
    text: &str,
    language: SessionLanguage,
    programming: bool,
) -> fmt::Result {
    if programming {
        write_code_text(destination, text, language)
    } else {
        crate::write_reader_text(destination, text, language)
    }
}

/// Write code without interpreting symbols as dates, abbreviations or units.
/// # Errors
/// Returns the destination writer's error.
pub fn write_code_text(
    destination: &mut impl Write,
    text: &str,
    language: SessionLanguage,
) -> fmt::Result {
    let mut first = true;
    for token in text.split_whitespace() {
        let mut start = 0;
        for (offset, character) in token.char_indices() {
            let Some(name) = symbol_name(character, PunctuationLevel::Everyone, language) else {
                continue;
            };
            write_identifier(destination, &token[start..offset], language, &mut first)?;
            write_piece(destination, name, &mut first)?;
            start = offset + character.len_utf8();
        }
        write_identifier(destination, &token[start..], language, &mut first)?;
    }
    Ok(())
}

// Separate camel case, acronyms and digits using the domain iterator.
fn write_identifier(
    destination: &mut impl Write,
    text: &str,
    language: SessionLanguage,
    first: &mut bool,
) -> fmt::Result {
    for part in partitions_identifier(text) {
        write_piece(destination, code_word(part, language), first)?;
    }
    Ok(())
}

// Keep the pronunciation table static so reading identifiers needs no allocation.
const CODE_WORDS: &[(&str, &str)] = &[
    ("async", "éisinc"),
    ("await", "awéit"),
    ("boolean", "búlian"),
    ("break", "bréik"),
    ("build", "bild"),
    ("case", "kéis"),
    ("catch", "cach"),
    ("commit", "comít"),
    ("debug", "dibág"),
    ("default", "difólt"),
    ("else", "els"),
    ("false", "fols"),
    ("fetch", "fech"),
    ("function", "fánkshon"),
    ("input", "ínput"),
    ("output", "áutput"),
    ("private", "práivet"),
    ("public", "páblic"),
    ("return", "ritérn"),
    ("string", "stríng"),
    ("switch", "suích"),
    ("true", "tru"),
    ("try", "trái"),
    ("while", "uáil"),
];

// Match whole identifier parts and leave acronyms and English sessions alone.
fn code_word(part: &str, language: SessionLanguage) -> &str {
    if language == SessionLanguage::English || !part.bytes().any(|byte| byte.is_ascii_lowercase()) {
        return part;
    }
    CODE_WORDS
        .iter()
        .find(|(word, _)| part.eq_ignore_ascii_case(word))
        .map_or(part, |(_, pronunciation)| *pronunciation)
}

// Insert one speech separator between code parts.
fn write_piece(destination: &mut impl Write, text: &str, first: &mut bool) -> fmt::Result {
    if !*first {
        destination.write_char(' ')?;
    }
    *first = false;
    destination.write_str(text)
}

#[cfg(test)]
mod test_suite {
    use super::*;

    // Preserve operators, delimiters and underscores in both languages.
    #[test]
    fn speaks_literal_code_parts() {
        let mut spanish = String::new();
        let mut english = String::new();
        let code = "itemCount = XMLParser(get_value42);";
        write_code_text(&mut spanish, code, SessionLanguage::Spanish).unwrap();
        write_code_text(&mut english, code, SessionLanguage::English).unwrap();
        assert_eq!(
            spanish,
            "item Count igual XML Parser paréntesis de apertura get guion bajo value 42 paréntesis de cierre punto y coma"
        );
        assert_eq!(
            english,
            "item Count equals XML Parser left parenthesis get underscore value 42 right parenthesis semicolon"
        );
    }

    // Match camel case and snake case without changing substrings or ordinary text.
    #[test]
    fn recognizes_code_words() {
        let code = "return buildOutput true_false builder TRUE español";
        let mut output = String::new();
        write_code_text(&mut output, code, SessionLanguage::Spanish).unwrap();
        assert_eq!(
            output,
            "ritérn bild áutput tru guion bajo fols builder TRUE español"
        );
        output.clear();
        write_code_text(&mut output, code, SessionLanguage::English).unwrap();
        assert_eq!(
            output,
            "return build Output true underscore false builder TRUE español"
        );
        output.clear();
        write_text_profile(&mut output, "return build", SessionLanguage::Spanish, false).unwrap();
        assert_eq!(output, "return build");
    }

    // Keep punctuation-only lines and repeated operators audible.
    #[test]
    fn speaks_each_operator() {
        let mut output = String::new();
        write_code_text(&mut output, "!= &&", SessionLanguage::English).unwrap();
        assert_eq!(output, "exclamation mark equals ampersand ampersand");
    }
}
