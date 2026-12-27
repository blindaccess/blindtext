//! Language and presentation preferences grouped in a pure profile.

use thiserror::Error;

use crate::presentation::{NumberStyle, PunctuationLevel, StyleUppercase, Verbosity};

/// Error when validating a language tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum LanguageTagError {
    #[error("idioma.etiqueta_invalida")]
    LabelInvalidates,
}

/// Borrowed language tag validated with the basic syntax documented below.
///
/// Accepts an initial subtag of 2 to 8 ASCII letters and, optionally, subtags separated by hyphens
/// of 1 to 8 ASCII alphanumeric characters. This partial syntactic validation does not implement
/// all the rules nor the canonicalization of bcp 47.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Language<'a>(&'a str);

impl<'a> Language<'a> {
    /// Validates a language tag and keeps it borrowed.
    ///
    /// # Errors
    ///
    /// Returns [`ErrorIdioma::EtiquetaInvalida`] if the tag does not meet the basic syntax
    /// described in [`Idioma`].
    pub fn new_item(accessible_label: &'a str) -> Result<Self, LanguageTagError> {
        let mut parts = accessible_label.split('-');
        let language = parts.next().ok_or(LanguageTagError::LabelInvalidates)?;
        if !(2..=8).contains(&language.len())
            || !language.bytes().all(|byte| byte.is_ascii_alphabetic())
            || parts.any(|part| {
                !(1..=8).contains(&part.len())
                    || !part.bytes().all(|byte| byte.is_ascii_alphanumeric())
            })
        {
            return Err(LanguageTagError::LabelInvalidates);
        }
        Ok(Self(accessible_label))
    }

    /// Returns the original tag, keeping its spelling.
    #[must_use]
    pub const fn accessible_label(self) -> &'a str {
        self.0
    }
}

/// Pure presentation preferences associated with a profile name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Profile<'a> {
    pub object_name: &'a str,
    pub language: Language<'a>,
    pub verbosity: Verbosity,
    pub level_score: PunctuationLevel,
    pub style_uppercase: StyleUppercase,
    pub style_numbers: NumberStyle,
}

#[cfg(test)]
mod test_suite {
    #![allow(clippy::unwrap_used)]

    use super::{Language, LanguageTagError};

    #[test]
    fn accepts_language_and_region_tag() {
        assert_eq!(
            Language::new_item("es-AR").unwrap().accessible_label(),
            "es-AR"
        );
    }

    #[test]
    fn accepts_ascii_subtags_with_hyphen() {
        assert_eq!(
            Language::new_item("en-US-u-ca-gregory")
                .unwrap()
                .accessible_label(),
            "en-US-u-ca-gregory"
        );
    }

    #[test]
    fn rejects_empty_malformed_or_control_labels() {
        for accessible_label in ["", "e", "-AR", "es-", "es--AR", "es_US", "es-\nAR"] {
            assert_eq!(
                Language::new_item(accessible_label),
                Err(LanguageTagError::LabelInvalidates),
                "etiqueta rechazada: {accessible_label:?}"
            );
        }
    }
}
