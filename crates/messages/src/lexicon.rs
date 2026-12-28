//! Spanish lexical aids for abbreviations, symbols and addresses.
//!
//! The symbol catalog is explicit and bounded; general reading of Unicode and emojis is outside
//! this module.

use crate::language::SessionLanguage;
use domain::{KeyClipCharacter, PunctuationLevel};
use std::fmt::{self, Write};

/// Expands a Spanish abbreviation included in the catalog.
#[must_use]
pub fn text_abbreviation(abbreviation: &str) -> Option<&'static str> {
    [
        ("sr.", "señor"),
        ("sra.", "señora"),
        ("dr.", "doctor"),
        ("dra.", "doctora"),
        ("etc.", "etcétera"),
        ("p.ej.", "por ejemplo"),
        ("aprox.", "aproximadamente"),
        ("av.", "avenida"),
        ("nro.", "número"),
    ]
    .into_iter()
    .find_map(|(keycode, spoken_text)| {
        abbreviation
            .eq_ignore_ascii_case(keycode)
            .then_some(spoken_text)
    })
}

/// Writes the spoken name of a single character, for the cursor announcement and deletion: blanks
/// by their name, signs by their own name, and the rest as is. A control character with no name is
/// not spoken.
///
/// # Errors
/// Propagates the writer's first error; a `TextoFijo` never fails.
pub fn write_character(
    destination: &mut impl std::fmt::Write,
    character: char,
) -> std::fmt::Result {
    write_character_in(destination, character, SessionLanguage::Spanish)
}

/// Speaks a standalone character using the session language.
///
/// # Errors
/// Returns the destination writer's error.
pub fn write_character_in(
    destination: &mut impl std::fmt::Write,
    character: char,
    language: SessionLanguage,
) -> std::fmt::Result {
    match character {
        ' ' => destination.write_str(language.text("espacio", "space")),
        '\t' => destination.write_str(language.text("tabulación", "tab")),
        '\n' | '\r' => destination.write_str(language.text("salto de línea", "line break")),
        _ => match symbol_name(character, PunctuationLevel::Everyone, language)
            .or_else(|| unseen_name(character, language))
        {
            Some(object_name) => destination.write_str(object_name),
            None if character.is_control() => Ok(()),
            None => destination.write_char(character),
        },
    }
}

/// The name of a character that has no sign nor sound, such as Escape inside a text.
#[must_use]
pub const fn control_character(language: SessionLanguage) -> &'static str {
    language.text("carácter de control", "control character")
}

/// The character that stands for an object inside a text.
pub(crate) const OBJECT: char = '\u{fffc}';

pub(crate) const fn object_name(language: SessionLanguage) -> &'static str {
    language.text("objeto", "object")
}

/// Whether a character has no sign nor sound of its own.
pub(crate) fn is_unseen(character: char) -> bool {
    unseen_name(character, SessionLanguage::Spanish).is_some()
}

// Name the characters without a sign or a sound, so that no movement of the cursor is silent.
fn unseen_name(character: char, language: SessionLanguage) -> Option<&'static str> {
    Some(match character {
        '\u{a0}' | '\u{2007}' | '\u{202f}' => language.text("espacio duro", "no-break space"),
        '\u{ad}' => language.text("guion opcional", "soft hyphen"),
        OBJECT => object_name(language),
        '\u{200b}'..='\u{200f}'
        | '\u{202a}'..='\u{202e}'
        | '\u{2060}'..='\u{2069}'
        | '\u{fe00}'..='\u{fe0f}'
        | '\u{feff}' => language.text("carácter invisible", "invisible character"),
        _ if character.is_whitespace() => language.text("espacio", "space"),
        _ => return None,
    })
}

/// Writes the word that announces a capital letter before it is spoken (decision 0108).
///
/// # Errors
/// Returns the writer's error.
pub fn write_capital_word(
    destination: &mut impl std::fmt::Write,
    language: SessionLanguage,
) -> std::fmt::Result {
    destination.write_str(language.text("mayúscula ", "capital "))
}

/// Lowercase letters of the package, including the diacritic variants.
pub const LETTERS_PACKAGE_DANIELA: &str = "abcdefghijklmnñopqrstuvwxyzáéíóúü";

/// Clip key representing the character the reader announces.
#[must_use]
pub fn key_clip_character(character: char) -> Option<KeyClipCharacter> {
    if character.is_ascii_digit() {
        return Some(KeyClipCharacter::Digit(character as u8 - b'0'));
    }
    if name_symbol(character, PunctuationLevel::Everyone).is_some() {
        return Some(KeyClipCharacter::Sign(character));
    }
    let is_letter = character.is_ascii_alphabetic()
        || LETTERS_PACKAGE_DANIELA.contains(character)
        || LETTERS_PACKAGE_DANIELA
            .chars()
            .any(|letter| letter.to_uppercase().eq(std::iter::once(character)));
    is_letter.then_some(KeyClipCharacter::Letter(character))
}

/// Returns the Spanish name of a sign according to the punctuation level.
///
/// `algunos` names frequent phrase signs; `la mayoría` adds separators and quotes; `todos` adds the
/// remaining ASCII symbols and the listed Unicode signs.
#[must_use]
pub fn name_symbol(symbol: char, tier: PunctuationLevel) -> Option<&'static str> {
    symbol_name(symbol, tier, SessionLanguage::Spanish)
}

pub(crate) fn symbol_name(
    symbol: char,
    tier: PunctuationLevel,
    language: SessionLanguage,
) -> Option<&'static str> {
    let Some((spanish, english, class_kind)) = symbol_labels(symbol) else {
        return match tier {
            PunctuationLevel::Everyone => crate::symbols_mathematical::name(symbol, language),
            _ => None,
        };
    };
    let object_name = language.text(spanish, english);
    match tier {
        PunctuationLevel::NothingSelected => None,
        PunctuationLevel::Several => match class_kind {
            SymbolClass::Frequent => Some(object_name),
            SymbolClass::Common | SymbolClass::Additional => None,
        },
        PunctuationLevel::TheMajority => match class_kind {
            SymbolClass::Frequent | SymbolClass::Common => Some(object_name),
            SymbolClass::Additional => None,
        },
        PunctuationLevel::Everyone => Some(object_name),
    }
}

#[derive(Clone, Copy)]
enum SymbolClass {
    Frequent,
    Common,
    Additional,
}

type SymbolLabels = (&'static str, &'static str, SymbolClass);

// Index ASCII labels directly when reading punctuation.
const ASCII_SYMBOLS: [Option<SymbolLabels>; 128] = {
    use SymbolClass::{Additional, Common, Frequent};

    let mut names = [None; 128];
    names['!' as usize] = Some(("exclamación", "exclamation mark", Frequent));
    names['"' as usize] = Some(("comillas dobles", "double quote", Common));
    names['#' as usize] = Some(("numeral", "number sign", Additional));
    names['$' as usize] = Some(("signo dólar", "dollar sign", Additional));
    names['%' as usize] = Some(("por ciento", "percent", Additional));
    names['&' as usize] = Some(("y comercial", "ampersand", Additional));
    names['\'' as usize] = Some(("comilla simple", "apostrophe", Common));
    names['(' as usize] = Some(("paréntesis de apertura", "left parenthesis", Common));
    names[')' as usize] = Some(("paréntesis de cierre", "right parenthesis", Common));
    names['*' as usize] = Some(("asterisco", "asterisk", Additional));
    names['+' as usize] = Some(("más", "plus", Additional));
    names[',' as usize] = Some(("coma", "comma", Frequent));
    names['-' as usize] = Some(("guion", "hyphen", Common));
    names['.' as usize] = Some(("punto", "period", Frequent));
    names['/' as usize] = Some(("barra", "slash", Additional));
    names[':' as usize] = Some(("dos puntos", "colon", Common));
    names[';' as usize] = Some(("punto y coma", "semicolon", Common));
    names['<' as usize] = Some(("menor que", "less than", Additional));
    names['=' as usize] = Some(("igual", "equals", Additional));
    names['>' as usize] = Some(("mayor que", "greater than", Additional));
    names['?' as usize] = Some(("interrogación", "question mark", Frequent));
    names['@' as usize] = Some(("arroba", "at sign", Additional));
    names['[' as usize] = Some(("corchete de apertura", "left bracket", Common));
    names['\\' as usize] = Some(("barra invertida", "backslash", Additional));
    names[']' as usize] = Some(("corchete de cierre", "right bracket", Common));
    names['^' as usize] = Some(("acento circunflejo", "caret", Additional));
    names['_' as usize] = Some(("guion bajo", "underscore", Additional));
    names['`' as usize] = Some(("acento grave", "grave accent", Additional));
    names['{' as usize] = Some(("llave de apertura", "left brace", Common));
    names['|' as usize] = Some(("barra vertical", "vertical bar", Additional));
    names['}' as usize] = Some(("llave de cierre", "right brace", Common));
    names['~' as usize] = Some(("virgulilla", "tilde", Additional));
    names
};

// Order the remaining labels by code point.
const UNICODE_SYMBOLS: &[(char, SymbolLabels)] = &[
    (
        '¡',
        (
            "exclamación de apertura",
            "inverted exclamation mark",
            SymbolClass::Frequent,
        ),
    ),
    (
        '«',
        (
            "comillas angulares de apertura",
            "left angle quote",
            SymbolClass::Common,
        ),
    ),
    (
        '»',
        (
            "comillas angulares de cierre",
            "right angle quote",
            SymbolClass::Common,
        ),
    ),
    (
        '¿',
        (
            "interrogación de apertura",
            "inverted question mark",
            SymbolClass::Frequent,
        ),
    ),
    ('–', ("guion medio", "en dash", SymbolClass::Common)),
    ('—', ("raya", "em dash", SymbolClass::Common)),
    (
        '‘',
        (
            "comilla simple de apertura",
            "left single quote",
            SymbolClass::Common,
        ),
    ),
    (
        '’',
        (
            "comilla simple de cierre",
            "right single quote",
            SymbolClass::Common,
        ),
    ),
    (
        '“',
        (
            "comillas de apertura",
            "left double quote",
            SymbolClass::Common,
        ),
    ),
    (
        '”',
        (
            "comillas de cierre",
            "right double quote",
            SymbolClass::Common,
        ),
    ),
    ('…', ("puntos suspensivos", "ellipsis", SymbolClass::Common)),
];

fn symbol_labels(symbol: char) -> Option<SymbolLabels> {
    if symbol.is_ascii() {
        return ASCII_SYMBOLS[symbol as usize];
    }
    UNICODE_SYMBOLS
        .binary_search_by_key(&symbol, |(character, _)| *character)
        .ok()
        .map(|index| UNICODE_SYMBOLS[index].1)
}

/// Writes an email address naming the at sign, dots and separators without altering its content.
///
/// Letters, digits and unrecognized symbols are written as they arrive; the address is not
/// validated nor interpreted.
///
/// # Errors
///
/// Returns the writer's error if it cannot complete the output.
pub fn write_mail(spoken_text: &str, destination: &mut impl Write) -> fmt::Result {
    write_with_separators(spoken_text, destination)
}

/// Writes a path naming slashes and separators without interpreting the file system.
///
/// # Errors
///
/// Returns the writer's error if it cannot complete the output.
pub fn write_path(spoken_text: &str, destination: &mut impl Write) -> fmt::Result {
    write_with_separators(spoken_text, destination)
}

/// Writes a web address naming separators without validating or normalizing the address.
///
/// Does not recognize schemes, controls or components; keeps the letters, digits and symbols that
/// are not in the separator catalog.
///
/// # Errors
///
/// Returns the writer's error if it cannot complete the output.
pub fn write_url(spoken_text: &str, destination: &mut impl Write) -> fmt::Result {
    write_with_separators(spoken_text, destination)
}

fn write_with_separators(spoken_text: &str, destination: &mut impl Write) -> fmt::Result {
    let mut characters = spoken_text.chars().peekable();
    let mut there_is_output = false;
    let mut last_is_space = false;

    while let Some(character) = characters.next() {
        if let Some(object_name) = name_separator(character) {
            if there_is_output && !last_is_space {
                destination.write_char(' ')?;
            }
            destination.write_str(object_name)?;
            there_is_output = true;
            last_is_space = false;
            if characters
                .peek()
                .is_some_and(|following| !following.is_whitespace())
            {
                destination.write_char(' ')?;
                last_is_space = true;
            }
        } else {
            destination.write_char(character)?;
            there_is_output = true;
            last_is_space = character.is_whitespace();
        }
    }

    Ok(())
}

fn name_separator(character: char) -> Option<&'static str> {
    match character {
        '@' => Some("arroba"),
        '.' => Some("punto"),
        '/' => Some("barra"),
        '\\' => Some("barra invertida"),
        ':' => Some("dos puntos"),
        '-' => Some("guion"),
        '_' => Some("guion bajo"),
        _ => None,
    }
}

#[cfg(test)]
mod test_suite {
    #![allow(clippy::unwrap_used)]

    use super::{name_symbol, text_abbreviation, write_mail, write_path, write_url};
    use crate::{language::SessionLanguage, write_character, write_character_in};
    use domain::PunctuationLevel;
    use std::fmt::{self, Write};

    #[test]
    fn expands_documented_abbreviations_and_leaves_unknowns_unchanged() {
        for (abbreviation, spoken_text) in [
            ("sr.", "señor"),
            ("sra.", "señora"),
            ("dr.", "doctor"),
            ("dra.", "doctora"),
            ("etc.", "etcétera"),
            ("p.ej.", "por ejemplo"),
            ("aprox.", "aproximadamente"),
            ("av.", "avenida"),
            ("nro.", "número"),
        ] {
            assert_eq!(text_abbreviation(abbreviation), Some(spoken_text));
        }
        assert_eq!(text_abbreviation("Sr."), Some("señor"));
        assert_eq!(text_abbreviation("DR."), Some("doctor"));
        assert_eq!(text_abbreviation("Dra."), Some("doctora"));
        assert_eq!(text_abbreviation("xyz."), None);
        assert_eq!(text_abbreviation("XYZ."), None);
    }

    #[test]
    fn punctuation_levels_have_explicit_classification() {
        assert_eq!(name_symbol('?', PunctuationLevel::NothingSelected), None);
        assert_eq!(
            name_symbol('?', PunctuationLevel::Several),
            Some("interrogación")
        );
        assert_eq!(name_symbol(';', PunctuationLevel::Several), None);
        assert_eq!(
            name_symbol(';', PunctuationLevel::TheMajority),
            Some("punto y coma")
        );
        assert_eq!(name_symbol('_', PunctuationLevel::TheMajority), None);
        assert_eq!(
            name_symbol('_', PunctuationLevel::Everyone),
            Some("guion bajo")
        );
        assert_eq!(name_symbol('a', PunctuationLevel::Everyone), None);
    }

    #[test]
    fn speaks_characters_by_language_and_skips_unnamed_controls() {
        for (character, expected) in [
            (' ', "space"),
            ('@', "at sign"),
            ('√', "square root"),
            ('ñ', "ñ"),
            ('\u{a0}', "no-break space"),
            ('\u{2003}', "space"),
            ('\u{200d}', "invisible character"),
            ('\0', ""),
        ] {
            let mut text = String::new();
            write_character_in(&mut text, character, SessionLanguage::English).unwrap();
            assert_eq!(text, expected);
        }
    }

    #[test]
    fn names_ascii_and_spanish_unicode_symbols() {
        for (symbol, spoken_text) in [
            ('¿', "interrogación de apertura"),
            ('¡', "exclamación de apertura"),
            ('–', "guion medio"),
            ('—', "raya"),
            ('…', "puntos suspensivos"),
            ('“', "comillas de apertura"),
            ('”', "comillas de cierre"),
            ('«', "comillas angulares de apertura"),
            ('»', "comillas angulares de cierre"),
            ('/', "barra"),
            ('\\', "barra invertida"),
            ('@', "arroba"),
            ('.', "punto"),
            (':', "dos puntos"),
            ('-', "guion"),
            ('_', "guion bajo"),
        ] {
            assert_eq!(
                name_symbol(symbol, PunctuationLevel::Everyone),
                Some(spoken_text)
            );
        }
    }

    #[test]
    fn math_symbols_are_named_only_in_say_all_and_character_modes() {
        for (symbol, object_name, _) in crate::symbols_mathematical::CATALOG {
            assert_eq!(name_symbol(symbol, PunctuationLevel::NothingSelected), None);
            assert_eq!(name_symbol(symbol, PunctuationLevel::Several), None);
            assert_eq!(name_symbol(symbol, PunctuationLevel::TheMajority), None);
            assert_eq!(
                name_symbol(symbol, PunctuationLevel::Everyone),
                Some(object_name)
            );

            let mut written = String::new();
            write_character(&mut written, symbol).unwrap();
            assert_eq!(written, object_name);
        }
    }

    fn write_to_text(output_writer: impl FnOnce(&mut String) -> fmt::Result) -> String {
        let mut spoken_text = String::new();
        output_writer(&mut spoken_text).unwrap();
        spoken_text
    }

    #[test]
    fn writes_email_path_and_url_without_losing_content() {
        assert_eq!(
            write_to_text(|destination| write_mail("ana.perez@example.com", destination)),
            "ana punto perez arroba example punto com"
        );
        assert_eq!(
            write_to_text(|destination| write_path("/home/ana/informe_final.txt", destination)),
            "barra home barra ana barra informe guion bajo final punto txt"
        );
        assert_eq!(
            write_to_text(|destination| write_url("https://ejemplo.ar/a-b", destination)),
            "https dos puntos barra barra ejemplo punto ar barra a guion b"
        );
        assert_eq!(
            write_to_text(|destination| write_path("C:\\Datos\\a.txt", destination)),
            "C dos puntos barra invertida Datos barra invertida a punto txt"
        );
        assert_eq!(
            write_to_text(|destination| write_url("scheme://a?x=1", destination)),
            "scheme dos puntos barra barra a?x=1"
        );
    }

    struct WriterLimited<'a> {
        buffer: &'a mut [u8],
        written_items: usize,
    }

    impl Write for WriterLimited<'_> {
        fn write_str(&mut self, spoken_text: &str) -> fmt::Result {
            let Some(end_point) = self.written_items.checked_add(spoken_text.len()) else {
                return Err(fmt::Error);
            };
            if end_point > self.buffer.len() {
                return Err(fmt::Error);
            }
            self.buffer[self.written_items..end_point].copy_from_slice(spoken_text.as_bytes());
            self.written_items = end_point;
            Ok(())
        }
    }

    #[test]
    fn writers_insufficient_propagate_the_error_of_format() {
        let mut buffer = [];
        let mut output_writer = WriterLimited {
            buffer: &mut buffer,
            written_items: 0,
        };
        assert_eq!(write_mail("a@b", &mut output_writer), Err(fmt::Error));
        assert_eq!(write_path("/tmp/a", &mut output_writer), Err(fmt::Error));
        assert_eq!(write_url("https://a", &mut output_writer), Err(fmt::Error));
    }
}
