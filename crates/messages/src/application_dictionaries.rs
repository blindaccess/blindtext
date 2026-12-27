//! Explicit selection of already-prepared indices, without discovering applications.

use domain::{
    ApplicationDictionaryKey, ErrorConfigurationDictionaries, validate_keys_dictionaries,
};

use crate::{NormalizationOptions, PronunciationDictionary};

/// The key and the index strings must outlive the registry.
#[derive(Debug)]
pub struct ProfileDictionary<'a> {
    /// Explicit configuration key.
    pub keycode: &'a ApplicationDictionaryKey,
    /// Index that lends the loaded entries.
    pub dictionary: PronunciationDictionary<'a>,
}

/// Indices prepared outside the fast path; it does not own the borrowed data.
#[derive(Debug)]
pub struct RecordDictionaries<'a> {
    global: PronunciationDictionary<'a>,
    profiles: Vec<ProfileDictionary<'a>>,
}

impl<'a> RecordDictionaries<'a> {
    /// Validates and sorts the profiles before publishing the registry.
    ///
    /// # Errors
    /// Rejects repeated keys or more than 32 profiles.
    pub fn new_item(
        global: PronunciationDictionary<'a>,
        mut profiles: Vec<ProfileDictionary<'a>>,
    ) -> Result<Self, ErrorConfigurationDictionaries> {
        validate_keys_dictionaries(profiles.iter().map(|user_profile| user_profile.keycode))?;
        profiles.sort_unstable_by(|a, b| a.keycode.cmp(b.keycode));
        Ok(Self { global, profiles })
    }

    /// Selects by exact key; a missing or unknown key uses only the global one. Does not reserve or
    /// change the other options. The caller determines the key.
    #[must_use]
    pub fn options<'s>(
        &'s self,
        keycode: Option<&ApplicationDictionaryKey>,
        mut base: NormalizationOptions<'s>,
    ) -> NormalizationOptions<'s> {
        base.dictionary_global = &self.global;
        base.dictionary_application = keycode
            .and_then(|keycode| {
                self.profiles
                    .binary_search_by(|user_profile| user_profile.keycode.cmp(keycode))
                    .ok()
            })
            .map_or(&crate::normalization::DICTIONARY_EMPTY, |item_index| {
                &self.profiles[item_index].dictionary
            });
        base
    }
}

/// Translates key errors without revealing their content.
#[must_use]
pub const fn text_error_key_dictionary(
    error: domain::ApplicationDictionaryKeyError,
) -> &'static str {
    match error {
        domain::ApplicationDictionaryKeyError::Empties => {
            "la clave del diccionario está vacía; escribe una clave"
        }
        domain::ApplicationDictionaryKeyError::TooMuchLong => {
            "la clave del diccionario supera 128 bytes UTF-8; acórtala"
        }
        domain::ApplicationDictionaryKeyError::CharacterInvalid => {
            "la clave del diccionario contiene espacios o caracteres de control; quítalos"
        }
    }
}

/// Translates configuration errors without revealing keys or content.
#[must_use]
pub const fn text_error_configuration_dictionaries(
    error: ErrorConfigurationDictionaries,
) -> &'static str {
    match error {
        ErrorConfigurationDictionaries::TooManyProfiles => {
            "la configuración supera 32 diccionarios por aplicación; reduce la cantidad"
        }
        ErrorConfigurationDictionaries::KeyDuplicate => {
            "la configuración contiene una clave de diccionario repetida; elimina el duplicado"
        }
    }
}

/// Describes the cause and a possible action, without showing keys or contents.
#[must_use]
pub const fn text_error_load_dictionaries(
    error: domain::CodeErrorLoadDictionaries,
) -> &'static str {
    use domain::CodeErrorLoadDictionaries as Code;
    match error {
        Code::TooManyProfiles => {
            text_error_configuration_dictionaries(ErrorConfigurationDictionaries::TooManyProfiles)
        }
        Code::KeyDuplicate => {
            text_error_configuration_dictionaries(ErrorConfigurationDictionaries::KeyDuplicate)
        }
        Code::Io => "no se pudo leer un archivo de diccionario; comprueba la ruta y los permisos",
        Code::Utf8 => "un archivo de diccionario no contiene UTF-8 válido; corrige su codificación",
        Code::LimitFile => {
            "un archivo de diccionario supera el tamaño permitido; reduce su contenido"
        }
        Code::LimitEntries => {
            "un diccionario supera la cantidad de entradas permitida; reduce sus entradas"
        }
        Code::LineInvalidates => "un diccionario contiene una línea inválida; corrige su formato",
        Code::Reserve => {
            "no se pudo reservar memoria para los diccionarios; libera memoria y vuelve a intentarlo"
        }
        Code::LimitTotal => {
            "los diccionarios superan el límite total permitido; reduce su contenido"
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::*;
    use crate::{DictionaryEntry, normalize};

    const GLOBAL: [DictionaryEntry<'static>; 2] = [
        DictionaryEntry {
            original: "hola",
            pronunciation: "global",
        },
        DictionaryEntry {
            original: "solo",
            pronunciation: "respaldo",
        },
    ];
    const LOCAL_A: [DictionaryEntry<'static>; 1] = [DictionaryEntry {
        original: "hola",
        pronunciation: "",
    }];
    const LOCAL_B: [DictionaryEntry<'static>; 1] = [DictionaryEntry {
        original: "hola",
        pronunciation: "local",
    }];

    fn item_index<'a>(entries: &[DictionaryEntry<'a>]) -> PronunciationDictionary<'a> {
        PronunciationDictionary::new_item(entries)
    }

    #[test]
    fn selects_by_key_and_preserves_options_and_precedence() {
        let a = ApplicationDictionaryKey::new_item("a").unwrap();
        let b = ApplicationDictionaryKey::new_item("b").unwrap();
        let absent = ApplicationDictionaryKey::new_item("ausente").unwrap();
        let registration = RecordDictionaries::new_item(
            item_index(&GLOBAL),
            vec![
                ProfileDictionary {
                    keycode: &b,
                    dictionary: item_index(&LOCAL_B),
                },
                ProfileDictionary {
                    keycode: &a,
                    dictionary: item_index(&LOCAL_A),
                },
            ],
        )
        .unwrap();
        for (keycode, anticipated) in [
            (Some(&a), " respaldo"),
            (Some(&b), "local respaldo"),
            (Some(&absent), "global respaldo"),
            (None, "global respaldo"),
        ] {
            let base = NormalizationOptions {
                separate_identifiers: true,
                ..NormalizationOptions::default()
            };
            let options = registration.options(keycode, base);
            assert!(options.separate_identifiers);
            let mut outcome = String::new();
            normalize("hola solo", options, &mut outcome).unwrap();
            assert_eq!(outcome, anticipated);
        }
    }

    #[test]
    fn rejects_duplicate_keys_and_too_many_profiles() {
        let key_codes: Vec<_> = (0..33)
            .map(|i| ApplicationDictionaryKey::new_item(&i.to_string()).unwrap())
            .collect();
        let make = |keycode| ProfileDictionary {
            keycode,
            dictionary: PronunciationDictionary::EMPTY,
        };
        assert!(matches!(
            RecordDictionaries::new_item(
                PronunciationDictionary::EMPTY,
                vec![make(&key_codes[0]), make(&key_codes[0])]
            ),
            Err(ErrorConfigurationDictionaries::KeyDuplicate)
        ));
        assert!(matches!(
            RecordDictionaries::new_item(
                PronunciationDictionary::EMPTY,
                key_codes.iter().map(make).collect()
            ),
            Err(ErrorConfigurationDictionaries::TooManyProfiles)
        ));
    }
}
