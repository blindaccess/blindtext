//! Phrase for a progress bar's advance.

use std::fmt::{self, Write};

use domain::ProgressPercent;

use crate::language::SessionLanguage;
use crate::speak_focus::CAPACITY_PHRASE_FOCUS;

/// Bytes of the name of a bar that leave room for its value in the same phrase.
pub const CAPACITY_LABEL: usize = CAPACITY_PHRASE_FOCUS - 24;

/// Writes the accessible name and the percentage of the bar.
///
/// # Errors
/// The destination did not accept the text.
pub fn write_progress(
    destination: &mut impl Write,
    name: Option<&str>,
    percent: ProgressPercent,
    language: SessionLanguage,
) -> fmt::Result {
    let label = name
        .filter(|name| !name.trim().is_empty())
        .unwrap_or(language.text("Progreso", "Progress"));
    let unit = language.text("por ciento", "percent");
    write!(destination, "{label}, {} {unit}.", percent.value())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use domain::TextFixed;

    use super::*;

    // A name of any length lets the end of the bar be heard, whole.
    #[test]
    fn the_value_fits_after_the_longest_name() {
        for name in ["x".repeat(300), "ñandú ".repeat(60)] {
            for (language, end) in [
                (SessionLanguage::Spanish, ", 100 por ciento."),
                (SessionLanguage::English, ", 100 percent."),
            ] {
                let mut label = TextFixed::<CAPACITY_LABEL>::new_item();
                label.write_str(&name).unwrap();
                label.drop_cut_word();
                let mut phrase = TextFixed::<CAPACITY_PHRASE_FOCUS>::new_item();
                let whole = ProgressPercent::from_range(100.0, 0.0, 100.0).unwrap();
                write_progress(&mut phrase, Some(label.as_str()), whole, language).unwrap();
                assert!(phrase.as_str().ends_with(end) && !phrase.trimmed());
            }
        }
    }
}
