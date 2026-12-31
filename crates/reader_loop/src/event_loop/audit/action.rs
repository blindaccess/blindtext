use std::fmt::Write;

use domain::{NavigationDirection, ReaderCommand, ReviewUnit, StyleUppercase};
use messages::language::SessionLanguage;
use messages::screen_reader::audit_empty_row;
use messages::write_reader_text;

use super::super::text_cursor::write_letter;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in super::super) struct ReviewAction {
    pub(super) unit: ReviewUnit,
    pub(super) direction: Option<NavigationDirection>,
}

impl ReviewAction {
    pub(super) const READ_LINE: Self = Self {
        unit: ReviewUnit::Line,
        direction: None,
    };

    // Binds each shortcut to its unit and direction.
    pub(in super::super) fn from_command(command: ReaderCommand) -> Option<Self> {
        use NavigationDirection::{Next, Previous};
        use ReaderCommand::{
            CharacterNext, CharacterPrevious, LineNext, LinePrevious, ReadCharacterCurrent,
            ReadLineCurrent, ReadWordCurrent, WordNext, WordPrevious,
        };
        use ReviewUnit::{Character, Line, Word};
        let (unit, direction) = match command {
            ReadLineCurrent => (Line, None),
            LinePrevious => (Line, Some(Previous)),
            LineNext => (Line, Some(Next)),
            ReadWordCurrent => (Word, None),
            WordPrevious => (Word, Some(Previous)),
            WordNext => (Word, Some(Next)),
            ReadCharacterCurrent => (Character, None),
            CharacterPrevious => (Character, Some(Previous)),
            CharacterNext => (Character, Some(Next)),
            _ => return None,
        };
        Some(Self { unit, direction })
    }
}

// The character that a review by character reads alone.
pub(super) fn single_character(text: &str, unit: ReviewUnit) -> Option<char> {
    let mut characters = text.chars();
    let first = characters.next().filter(|_| unit == ReviewUnit::Character);
    first.filter(|_| characters.next().is_none())
}

// Names spaces and symbols when a single character is reviewed.
pub(super) fn write_unit(
    out: &mut impl Write,
    text: &str,
    (unit, capitals): (ReviewUnit, StyleUppercase),
    language: SessionLanguage,
) {
    if let Some(character) = single_character(text, unit) {
        let _ = write_letter(out, character, capitals, language);
        return;
    }
    let text = match unit {
        ReviewUnit::Character => text,
        _ => text.trim(),
    };
    let _ = if text.is_empty() {
        out.write_str(audit_empty_row(language))
    } else {
        write_reader_text(out, text, language)
    };
}

#[cfg(test)]
mod test_suite {
    use domain::{ReviewUnit, StyleUppercase};
    use messages::language::SessionLanguage;

    use super::{single_character, write_unit};

    // Review marks a capital letter read alone as the cursor does, and never a whole word.
    #[test]
    fn review_marks_only_a_capital_letter_read_alone() {
        for (text, unit, expected) in [
            ("A", ReviewUnit::Character, "mayúscula A"),
            ("a", ReviewUnit::Character, "a"),
            (" ", ReviewUnit::Character, "espacio"),
            ("A", ReviewUnit::Word, "A"),
            (" ", ReviewUnit::Line, "Línea vacía."),
        ] {
            let mut phrase = String::new();
            let style = (unit, StyleUppercase::Word);
            write_unit(&mut phrase, text, style, SessionLanguage::Spanish);
            assert_eq!(phrase, expected, "{text:?} {unit:?}");
        }
        assert_eq!(single_character("Á", ReviewUnit::Character), Some('Á'));
        assert_eq!(single_character("Á", ReviewUnit::Line), None);
    }
}
