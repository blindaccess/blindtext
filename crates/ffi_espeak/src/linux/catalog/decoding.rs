//! Bounded decoding shared by the C bytes and the pure tests.
use std::num::NonZeroU8;

use super::{ErrorCatalogVoices, FieldCatalogVoices, LanguageSpeechEspeak, PriorityLanguageEspeak};

pub(super) const MAXIMUM_VOICES: usize = 350;
pub(super) const MAXIMUM_BYTES_TEXT: usize = 1024;
pub(super) const MAXIMUM_BYTES_LANGUAGES: usize = 300;
pub(super) const MAXIMUM_LANGUAGES: usize = 32;

pub(super) fn book<T>(
    destination: &mut Vec<T>,
    quantity: usize,
    field: FieldCatalogVoices,
) -> Result<(), ErrorCatalogVoices> {
    destination
        .try_reserve_exact(quantity)
        .map_err(|source_object| ErrorCatalogVoices::Reserve {
            field,
            source_object,
        })
}

pub(super) fn read_text(
    bytes: &mut impl Iterator<Item = u8>,
    field: FieldCatalogVoices,
    greatest: usize,
) -> Result<String, ErrorCatalogVoices> {
    let mut value_copy = Vec::new();
    book(&mut value_copy, greatest, field)?;
    for byte in bytes.take(greatest) {
        if byte == 0 {
            return validate_text(value_copy, field);
        }
        value_copy.push(byte);
    }
    Err(ErrorCatalogVoices::WithoutTermination { field })
}

fn validate_text(bytes: Vec<u8>, field: FieldCatalogVoices) -> Result<String, ErrorCatalogVoices> {
    let value_copy =
        String::from_utf8(bytes).map_err(|source_object| ErrorCatalogVoices::Utf8 {
            field,
            source_object: source_object.utf8_error(),
        })?;
    if value_copy.trim().is_empty() {
        return Err(ErrorCatalogVoices::Blank { field });
    }
    Ok(value_copy)
}

pub(super) fn languages(
    bytes: impl Iterator<Item = u8>,
) -> Result<Vec<LanguageSpeechEspeak>, ErrorCatalogVoices> {
    let field = FieldCatalogVoices::Languages;
    let mut value_copy = Vec::new();
    book(&mut value_copy, MAXIMUM_LANGUAGES, field)?;
    let mut bounded = bytes.take(MAXIMUM_BYTES_LANGUAGES);
    loop {
        let byte = bounded
            .next()
            .ok_or(ErrorCatalogVoices::WithoutTermination { field })?;
        let Some(precedence) = NonZeroU8::new(byte) else {
            return validate_languages(value_copy);
        };
        if value_copy.len() == MAXIMUM_LANGUAGES {
            return Err(ErrorCatalogVoices::Limit {
                field,
                greatest: MAXIMUM_LANGUAGES,
            });
        }
        let accessible_label = read_text(
            &mut bounded,
            FieldCatalogVoices::LabelLanguage,
            MAXIMUM_BYTES_LANGUAGES,
        )?;
        value_copy.push(LanguageSpeechEspeak {
            accessible_label,
            precedence: PriorityLanguageEspeak(precedence),
        });
    }
}

fn validate_languages(
    value_copy: Vec<LanguageSpeechEspeak>,
) -> Result<Vec<LanguageSpeechEspeak>, ErrorCatalogVoices> {
    if value_copy.is_empty() {
        return Err(ErrorCatalogVoices::Blank {
            field: FieldCatalogVoices::Languages,
        });
    }
    Ok(value_copy)
}

#[cfg(test)]
mod test_suite;
