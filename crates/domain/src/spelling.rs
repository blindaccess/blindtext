//! Validated catalog for spelling characters without Unicode normalization.

use thiserror::Error;

/// UTF-8 byte limit of each letter's static name.
pub const MAX_NAME_PHONETIC_BYTES: usize = 64;
const MAX_ENTRIES_PHONETIC: usize = 128;

/// Name assigned to a letter in a spelling alphabet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NamePhonetic {
    pub letter: char,
    pub object_name: &'static str,
}

/// Error when validating a static spelling table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ErrorAlphabetPhonetic {
    #[error("alfabeto_fonetico.tabla_vacia")]
    TableEmpties,
    #[error("alfabeto_fonetico.demasiadas_entradas")]
    TooManyEntries,
    #[error("alfabeto_fonetico.nombre_vacio")]
    NameEmpty,
    #[error("alfabeto_fonetico.nombre_solo_espacios")]
    NameOnlySpaces,
    #[error("alfabeto_fonetico.nombre_muy_largo")]
    NameVeryLong,
    #[error("alfabeto_fonetico.nombre_con_nul")]
    NameWithNul,
    #[error("alfabeto_fonetico.nombre_con_control")]
    NameWithControl,
    #[error("alfabeto_fonetico.letra_duplicada")]
    LetterDuplicate,
}

/// Validated, borrowed view of a static spelling table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AlphabetPhonetic {
    names: &'static [NamePhonetic],
}

impl AlphabetPhonetic {
    /// Validates a static table without allocating memory.
    ///
    /// # Errors
    ///
    /// Returns [`ErrorAlfabetoFonetico::TablaVacia`] for a table without entries, or
    /// [`ErrorAlfabetoFonetico::DemasiadasEntradas`] if it exceeds 128 rows. It also fails if a
    /// letter repeats ignoring ASCII uppercase, or if a name is empty, contains only spaces,
    /// exceeds 64 UTF-8 bytes, or contains NUL or control characters.
    pub fn new_item(names: &'static [NamePhonetic]) -> Result<Self, ErrorAlphabetPhonetic> {
        if names.is_empty() {
            return Err(ErrorAlphabetPhonetic::TableEmpties);
        }
        if names.len() > MAX_ENTRIES_PHONETIC {
            return Err(ErrorAlphabetPhonetic::TooManyEntries);
        }
        for (item_index, input_entry) in names.iter().enumerate() {
            validate_name(input_entry.object_name)?;
            if names[..item_index]
                .iter()
                .any(|previous| keys_equal(previous.letter, input_entry.letter))
            {
                return Err(ErrorAlphabetPhonetic::LetterDuplicate);
            }
        }
        Ok(Self { names })
    }

    /// Looks up by code point; only matches ASCII letters regardless of case.
    #[must_use]
    pub fn object_name(self, letter: char) -> Option<&'static str> {
        self.names
            .iter()
            .find(|input_entry| keys_equal(input_entry.letter, letter))
            .map(|input_entry| input_entry.object_name)
    }
}

fn keys_equal(first_entry: char, second_entry: char) -> bool {
    first_entry.eq_ignore_ascii_case(&second_entry)
}

fn validate_name(object_name: &str) -> Result<(), ErrorAlphabetPhonetic> {
    if object_name.is_empty() {
        return Err(ErrorAlphabetPhonetic::NameEmpty);
    }
    if object_name.len() > MAX_NAME_PHONETIC_BYTES {
        return Err(ErrorAlphabetPhonetic::NameVeryLong);
    }
    if object_name.chars().all(char::is_whitespace) {
        return Err(ErrorAlphabetPhonetic::NameOnlySpaces);
    }
    for character in object_name.chars() {
        if character == '\0' {
            return Err(ErrorAlphabetPhonetic::NameWithNul);
        }
        if character.is_control() {
            return Err(ErrorAlphabetPhonetic::NameWithControl);
        }
    }
    Ok(())
}

/// Reading mode for a character: ordinary, or through spelling words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpellingMode {
    Ordinary,
    Phonetic(AlphabetPhonetic),
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::{
        AlphabetPhonetic, ErrorAlphabetPhonetic, MAX_NAME_PHONETIC_BYTES, NamePhonetic,
        SpellingMode,
    };

    static NAMES: [NamePhonetic; 2] = [
        NamePhonetic {
            letter: 'A',
            object_name: "Alfa",
        },
        NamePhonetic {
            letter: 'b',
            object_name: "Bravo",
        },
    ];
    static NAME_EMPTY: [NamePhonetic; 1] = [NamePhonetic {
        letter: 'x',
        object_name: "",
    }];
    static NAME_BLANK: [NamePhonetic; 1] = [NamePhonetic {
        letter: 'x',
        object_name: " \t",
    }];
    static NAME_LONG: [NamePhonetic; 1] = [NamePhonetic {
        letter: 'x',
        object_name: concat!("áááááááá", "áááááááá", "áááááááá", "áááááááá", "á"),
    }];
    static NAME_NUL: [NamePhonetic; 1] = [NamePhonetic {
        letter: 'x',
        object_name: "Al\0fa",
    }];
    static NAME_CONTROL: [NamePhonetic; 1] = [NamePhonetic {
        letter: 'x',
        object_name: "Al\u{7}fa",
    }];

    #[test]
    fn ascii_search_leaves_out_of_table_unicode_unchanged() {
        let alphabet = AlphabetPhonetic::new_item(&NAMES).unwrap();
        assert_eq!(alphabet.object_name('A'), Some("Alfa"));
        assert_eq!(alphabet.object_name('a'), Some("Alfa"));
        assert_eq!(alphabet.object_name('B'), Some("Bravo"));
        for character in ['ñ', 'Ñ', 'á', 'Á', '\u{301}', '?', ' '] {
            assert_eq!(alphabet.object_name(character), None);
        }
        let operation_mode = SpellingMode::Phonetic(alphabet);
        assert_eq!(operation_mode, SpellingMode::Phonetic(alphabet));
    }

    #[test]
    fn rejects_duplicate_keys_ignoring_ascii_case_only() {
        static DUPLICATES: [NamePhonetic; 2] = [
            NamePhonetic {
                letter: 'a',
                object_name: "Alfa",
            },
            NamePhonetic {
                letter: 'A',
                object_name: "Otra",
            },
        ];
        assert_eq!(
            AlphabetPhonetic::new_item(&DUPLICATES),
            Err(ErrorAlphabetPhonetic::LetterDuplicate)
        );
    }

    #[test]
    fn validates_row_limit_and_utf8_names() {
        static TOO_MANY: [NamePhonetic; 129] = [NamePhonetic {
            letter: 'a',
            object_name: "Alfa",
        }; 129];
        static LIMIT: [NamePhonetic; 1] = [NamePhonetic {
            letter: 'x',
            object_name: concat!("áááááááá", "áááááááá", "áááááááá", "áááááááá"),
        }];
        static EMPTY: [NamePhonetic; 0] = [];
        assert_eq!(LIMIT[0].object_name.len(), MAX_NAME_PHONETIC_BYTES);
        assert!(AlphabetPhonetic::new_item(&LIMIT).is_ok());
        assert_eq!(
            AlphabetPhonetic::new_item(&EMPTY),
            Err(ErrorAlphabetPhonetic::TableEmpties)
        );
        assert_eq!(
            AlphabetPhonetic::new_item(&TOO_MANY),
            Err(ErrorAlphabetPhonetic::TooManyEntries)
        );
    }

    #[test]
    fn rejects_empty_blank_oversized_nul_and_control_names() {
        for (table, error) in [
            (&NAME_EMPTY, ErrorAlphabetPhonetic::NameEmpty),
            (&NAME_BLANK, ErrorAlphabetPhonetic::NameOnlySpaces),
            (&NAME_LONG, ErrorAlphabetPhonetic::NameVeryLong),
            (&NAME_NUL, ErrorAlphabetPhonetic::NameWithNul),
            (&NAME_CONTROL, ErrorAlphabetPhonetic::NameWithControl),
        ] {
            assert_eq!(AlphabetPhonetic::new_item(table), Err(error));
        }
    }
}
