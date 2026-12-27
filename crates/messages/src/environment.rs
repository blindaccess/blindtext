//! Names of the desktop parts that need a label in Spanish.

use std::fmt;

use crate::language::SessionLanguage;

/// Name for the search field without a label in the overview.
#[must_use]
pub const fn search(language: SessionLanguage) -> &'static str {
    language.text("Buscar", "Search")
}

/// Translates the English name GNOME publishes and keeps the vendor's translation.
#[must_use]
pub const fn overview(object_name: &str, language: SessionLanguage) -> &str {
    match (object_name.as_bytes(), language) {
        (b"Overview", SessionLanguage::Spanish) => "Vista general",
        _ => object_name,
    }
}

/// Announces the opening of the view and the search available when starting to type.
///
/// # Errors
/// Returns the error of the target writer.
pub fn write_opening_view_general(
    destination: &mut impl fmt::Write,
    object_name: &str,
    language: SessionLanguage,
) -> fmt::Result {
    write!(
        destination,
        "{}. {}.",
        overview(object_name, language),
        search(language)
    )
}
