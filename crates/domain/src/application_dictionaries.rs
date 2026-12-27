//! Explicit configuration keys for per-application dictionaries.

use thiserror::Error;

/// Maximum number of dictionary profiles supported.
pub const MAX_DICTIONARIES_APPLICATION: usize = 32;
/// Limit in UTF-8 bytes of a key.
pub const MAX_KEY_DICTIONARY_BYTES: usize = 128;

/// Opaque configuration key; it does not prove the identity of a real application.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ApplicationDictionaryKey(String);

/// Reason why a key is not valid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ApplicationDictionaryKeyError {
    #[error("diccionario.clave_vacia")]
    /// The key is empty.
    Empties,
    #[error("diccionario.clave_demasiado_larga")]
    /// The key exceeds the byte limit.
    TooMuchLong,
    #[error("diccionario.clave_caracter_invalido")]
    /// The key contains spaces or control characters.
    CharacterInvalid,
}

impl ApplicationDictionaryKey {
    /// Validates the exact key without normalizing, and copies its content outside the fast path.
    ///
    /// # Errors
    /// Rejects empty keys, keys over 128 bytes, or keys with spaces or control characters.
    pub fn new_item(keycode: &str) -> Result<Self, ApplicationDictionaryKeyError> {
        if keycode.is_empty() {
            return Err(ApplicationDictionaryKeyError::Empties);
        }
        if keycode.len() > MAX_KEY_DICTIONARY_BYTES {
            return Err(ApplicationDictionaryKeyError::TooMuchLong);
        }
        if keycode.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Err(ApplicationDictionaryKeyError::CharacterInvalid);
        }
        Ok(Self(keycode.to_owned()))
    }

    /// Returns the exact key without copying it.
    #[must_use]
    pub fn string_view(&self) -> &str {
        &self.0
    }
}

/// Reason why the profile configuration is not valid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ErrorConfigurationDictionaries {
    #[error("diccionario.demasiados_perfiles")]
    /// The number of profiles exceeds the limit.
    TooManyProfiles,
    #[error("diccionario.clave_duplicada")]
    /// A key appears more than once.
    KeyDuplicate,
}

/// Checks the limit and exact uniqueness without reserving memory.
///
/// # Errors
/// Rejects more than 32 profiles or a repeated key.
pub fn validate_keys_dictionaries<'a>(
    key_codes: impl IntoIterator<Item = &'a ApplicationDictionaryKey>,
) -> Result<(), ErrorConfigurationDictionaries> {
    let mut views: [Option<&ApplicationDictionaryKey>; MAX_DICTIONARIES_APPLICATION] =
        [None; MAX_DICTIONARIES_APPLICATION];
    for (item_index, keycode) in key_codes.into_iter().enumerate() {
        if item_index >= MAX_DICTIONARIES_APPLICATION {
            return Err(ErrorConfigurationDictionaries::TooManyProfiles);
        }
        if views[..item_index].contains(&Some(keycode)) {
            return Err(ErrorConfigurationDictionaries::KeyDuplicate);
        }
        views[item_index] = Some(keycode);
    }
    Ok(())
}

/// Stable classification of failures when loading a dictionary configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeErrorLoadDictionaries {
    /// Number of profiles above the limit.
    TooManyProfiles,
    /// Clave repetida.
    KeyDuplicate,
    /// The file could not be read.
    Io,
    /// Content with invalid encoding.
    Utf8,
    /// Archivo demasiado grande.
    LimitFile,
    /// Too many entries in a file.
    LimitEntries,
    /// Invalid format line.
    LineInvalidates,
    /// Memory could not be reserved.
    Reserve,
    /// Total content above the limit.
    LimitTotal,
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::*;

    #[test]
    fn validates_bytes_and_characters_without_normalizing() {
        assert_eq!(
            ApplicationDictionaryKey::new_item(""),
            Err(ApplicationDictionaryKeyError::Empties)
        );
        assert_eq!(
            ApplicationDictionaryKey::new_item(&"ñ".repeat(65)),
            Err(ApplicationDictionaryKeyError::TooMuchLong)
        );
        assert_eq!(
            ApplicationDictionaryKey::new_item(&"ñ".repeat(64))
                .unwrap()
                .string_view()
                .len(),
            128
        );
        for keycode in ["a b", "a\u{2003}b", "a\0b", "a\nb"] {
            assert_eq!(
                ApplicationDictionaryKey::new_item(keycode),
                Err(ApplicationDictionaryKeyError::CharacterInvalid)
            );
        }
        assert_ne!(
            ApplicationDictionaryKey::new_item("App").unwrap(),
            ApplicationDictionaryKey::new_item("app").unwrap()
        );
        assert_ne!(
            ApplicationDictionaryKey::new_item("é").unwrap(),
            ApplicationDictionaryKey::new_item("e\u{301}").unwrap()
        );
    }

    #[test]
    fn limits_profiles_and_rejects_exact_duplicates() {
        let key_codes: Vec<_> = (0..33)
            .map(|i| ApplicationDictionaryKey::new_item(&i.to_string()).unwrap())
            .collect();
        assert_eq!(validate_keys_dictionaries(key_codes[..32].iter()), Ok(()));
        assert_eq!(
            validate_keys_dictionaries(key_codes.iter()),
            Err(ErrorConfigurationDictionaries::TooManyProfiles)
        );
        assert_eq!(
            validate_keys_dictionaries([&key_codes[0], &key_codes[1], &key_codes[0]]),
            Err(ErrorConfigurationDictionaries::KeyDuplicate)
        );
        assert_eq!(validate_keys_dictionaries([]), Ok(()));
    }
}
