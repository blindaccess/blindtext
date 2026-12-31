//! Spoken messages and formatting for the screen reader.

#![forbid(unsafe_code)]

pub mod action_list;
pub mod character_attributes;
pub mod cli_help;
pub mod clipboard;
pub mod command_notice;
pub mod configuration;
pub mod diagnostics;
pub mod environment;
pub mod indentation;
mod keyboard_help;
pub mod keyboard_locks;
pub mod language;
pub mod latency;
pub mod link_destination;
pub mod notification_history;
pub mod orca_import;
mod phonetic_alphabet;
pub mod progress_bar;
pub mod revision_edit;
pub mod screen_reader;
pub mod selection_text;
pub mod settings;
pub mod speak_focus;
pub mod system_report;
pub mod voices;
pub mod web;
pub mod window_title;
pub use keyboard_help::{
    COMMAND_WITHOUT_ASSIGN, END_MODE_LEARNING, LearningMessage, START_MODE_LEARNING,
    notification_unread, pass_next_key, sleep_mode, write_help_command, write_help_command_in,
};
pub use phonetic_alphabet::ALPHABET_PHONETIC_OACI;

mod roles;
mod states;
pub use roles::text_role;
pub use states::{
    text_state, text_state_absent, text_state_absent_for_role, text_state_for_role,
    window_minimization_text,
};
mod braille_roles;
pub use braille_roles::text_role_braille;
mod braille_line;
pub use braille_line::write_line_braille;

mod presentation;
pub use crate::presentation::{
    MessageCatalog, PresentationText, text_data, text_data_for_role, text_data_for_role_in,
};

/// Translation of language errors; the technical code of the domain is not announced.
#[must_use]
pub const fn text_error_language(error: domain::LanguageTagError) -> &'static str {
    match error {
        domain::LanguageTagError::LabelInvalidates => {
            "la etiqueta de idioma no tiene el formato admitido"
        }
    }
}

/// Translation of errors when navigating text.
#[must_use]
pub const fn text_error_position(error: domain::ErrorPositionText) -> &'static str {
    match error {
        domain::ErrorPositionText::StartGreaterThatEnd => "el inicio del rango supera el final",
        domain::ErrorPositionText::OutsideOfText => "la posición está fuera del texto",
    }
}

/// Translates failures when preparing a spelling table.
#[must_use]
pub const fn text_error_alphabet_phonetic(error: domain::ErrorAlphabetPhonetic) -> &'static str {
    match error {
        domain::ErrorAlphabetPhonetic::TableEmpties => {
            "el alfabeto fonético está vacío; agrega al menos una letra"
        }
        domain::ErrorAlphabetPhonetic::TooManyEntries => {
            "el alfabeto fonético supera 128 letras; reduce la cantidad de entradas"
        }
        domain::ErrorAlphabetPhonetic::NameEmpty => {
            "una letra no tiene nombre fonético; agrega un nombre"
        }
        domain::ErrorAlphabetPhonetic::NameOnlySpaces => {
            "un nombre fonético contiene solo espacios; escribe un nombre"
        }
        domain::ErrorAlphabetPhonetic::NameVeryLong => {
            "un nombre fonético supera 64 bytes UTF-8; acórtalo"
        }
        domain::ErrorAlphabetPhonetic::NameWithNul => {
            "un nombre fonético contiene un carácter nulo; quítalo"
        }
        domain::ErrorAlphabetPhonetic::NameWithControl => {
            "un nombre fonético contiene un carácter de control; quítalo"
        }
        domain::ErrorAlphabetPhonetic::LetterDuplicate => {
            "una letra aparece más de una vez; elimina la entrada duplicada"
        }
    }
}

mod amounts;
#[cfg(test)]
mod limited_writer;
mod numbers;
mod units;
pub use numbers::{
    ErrorOrdinal, write_cardinal, write_control_value, write_ordinal, write_ordinal_feminine,
    write_value_control,
};

mod timestamp;
pub use timestamp::{write_date, write_time};

mod lexicon;
mod symbols_mathematical;
mod symbols_unicode;
pub use lexicon::{
    LETTERS_PACKAGE_DANIELA, control_character, key_clip_character, name_symbol, text_abbreviation,
    write_capital_word, write_character, write_character_in, write_mail, write_path, write_url,
};

mod code_text;
pub use code_text::{write_code_text, write_text_profile};

mod repetitions;
pub use repetitions::write_repetitions;
mod normalization;
pub use normalization::{
    ContentKind, DictionaryEntry, NormalizationOptions, normalize, write_reader_text,
};

mod dictionary;
pub use dictionary::PronunciationDictionary;

mod application_dictionaries;
pub use application_dictionaries::{
    ProfileDictionary, RecordDictionaries, text_error_configuration_dictionaries,
    text_error_key_dictionary, text_error_load_dictionaries,
};

mod emojis;
pub use emojis::name_emoji;
