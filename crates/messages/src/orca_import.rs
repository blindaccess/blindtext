use crate::language::SessionLanguage;

/// Explain the import command and its optional profile ID.
pub const HELP_IMPORT_ORCA: &str = "Importa las preferencias compatibles de un perfil de Orca.";
pub const HELP_IMPORT_ORCA_ENGLISH: &str = "Import compatible preferences from an Orca profile.";
pub const HELP_ORCA_PROFILE: &str = "Identificador interno del perfil de Orca.";
pub const HELP_ORCA_PROFILE_ENGLISH: &str = "The internal ID of the Orca profile.";

/// Report an invalid profile ID.
#[must_use]
pub const fn invalid_profile(language: SessionLanguage) -> &'static str {
    language.text(
        "Usá el identificador interno del perfil de Orca, con letras minúsculas, números o guiones.",
        "Use the Orca profile's internal ID with lowercase letters, digits or hyphens.",
    )
}

/// Report a missing Orca profile.
#[must_use]
pub const fn missing_profile(language: SessionLanguage) -> &'static str {
    language.text(
        "Ese perfil de Orca no existe en GSettings.",
        "That Orca profile does not exist in GSettings.",
    )
}

/// Explain why the Orca settings could not be read.
#[must_use]
pub const fn unreadable_settings(language: SessionLanguage) -> &'static str {
    language.text(
        "No pude leer las preferencias de Orca. Esta importación necesita una versión de Orca que guarde perfiles en GSettings.",
        "Could not read Orca preferences. This import requires an Orca version that stores profiles in GSettings.",
    )
}
