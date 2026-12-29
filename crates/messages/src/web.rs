//! Navigation phrases and context of web documents.

use crate::language::SessionLanguage;
use domain::{AriaCurrent, AriaInvalid, AriaPopup, PageSummary, TextFixed, WebMetadata};

/// Offer a restart only when a previously open browser is silent.
#[must_use]
pub fn browser_restart(language: SessionLanguage) -> &'static str {
    language.text(
        "Si Chrome o Chromium no habla, cerrá todas sus ventanas y volvé a abrirlo.",
        "If Chrome or Chromium is silent, close all its windows and reopen it.",
    )
}

/// Announce the original word before the user chooses a replacement.
pub fn append_spelling_word<const N: usize>(
    out: &mut TextFixed<N>,
    language: SessionLanguage,
    word: &str,
) -> bool {
    use std::fmt::Write as _;
    if !out.is_empty() {
        let _ = out.write_str(". ");
    }
    let _ = out.write_str(language.text("Palabra mal escrita, ", "Misspelled word, "));
    let _ = crate::normalization::write_reader_text(out, word, language);
    true
}

// Whether each kind of element is feminine, with its Spanish and English names.
const SUMMARY_NAMES: [(bool, [&str; 2], [&str; 2]); 5] = [
    (
        false,
        ["punto de referencia", "puntos de referencia"],
        ["landmark", "landmarks"],
    ),
    (
        false,
        ["encabezado", "encabezados"],
        ["heading", "headings"],
    ),
    (false, ["formulario", "formularios"], ["form", "forms"]),
    (true, ["tabla", "tablas"], ["table", "tables"]),
    (false, ["enlace", "enlaces"], ["link", "links"]),
];

/// Appends the nonzero counts from the loaded document, or that nothing could be counted.
///
/// # Errors
/// Returns a formatting error if the destination is full.
pub fn write_page_summary(
    destination: &mut impl std::fmt::Write,
    language: SessionLanguage,
    summary: &PageSummary,
) -> std::fmt::Result {
    let counts = [
        summary.landmarks,
        summary.headings,
        summary.forms,
        summary.tables,
        summary.links,
    ];
    let mut separator = if summary.partial {
        language.text(
            ". Resumen parcial de la página. ",
            ". Partial page summary. ",
        )
    } else {
        language.text(". Resumen de la página. ", ". Page summary. ")
    };
    for (count, (feminine, spanish, english)) in counts.into_iter().zip(SUMMARY_NAMES) {
        if count == 0 {
            continue;
        }
        let form = usize::from(count != 1);
        destination.write_str(separator)?;
        crate::numbers::write_count(destination, count, feminine, language)?;
        write!(
            destination,
            " {}",
            language.text(spanish[form], english[form])
        )?;
        separator = ", ";
    }
    if summary.partial && counts == [0; 5] {
        destination.write_str(language.text(
            ". No se pudo hacer el resumen de la página",
            ". The page summary could not be made",
        ))?;
    }
    Ok(())
}

/// Identify the code editor without repeating the generic role description.
pub fn append_code_editor<const N: usize>(out: &mut TextFixed<N>, language: SessionLanguage) {
    append_metadata_part(out, None, language.text("editor de código", "code editor"));
}

/// Adds the ARIA declarations and returns whether they contributed text.
pub fn append_web_metadata<const N: usize>(
    out: &mut TextFixed<N>,
    language: SessionLanguage,
    metadata: &WebMetadata<'_>,
) -> bool {
    let parts = [
        (
            None,
            metadata.current.map(|value| aria_current(language, value)),
        ),
        (
            None,
            metadata.invalid.map(|value| aria_invalid(language, value)),
        ),
        (
            None,
            metadata.popup.map(|value| aria_popup(language, value)),
        ),
        (
            Some(language.text("Descripción del rol", "Role description")),
            metadata.role_description,
        ),
        (
            Some(language.text("Atajo", "Shortcut")),
            metadata.key_shortcuts,
        ),
    ];
    let previous = out.len();
    for (prefix, value) in parts {
        if let Some(value) = value {
            append_metadata_part(out, prefix, value);
        }
    }
    out.len() > previous
}

// Adds the data item with the separator that fits the phrase.
fn append_metadata_part<const N: usize>(out: &mut TextFixed<N>, prefix: Option<&str>, value: &str) {
    use std::fmt::Write as _;
    if !out.is_empty() {
        let _ = out.write_str(", ");
    }
    if let Some(prefix) = prefix {
        let _ = write!(out, "{prefix} ");
    }
    let _ = out.write_str(value);
}

// Finds the element marked as current in its context.
fn aria_current(language: SessionLanguage, value: AriaCurrent) -> &'static str {
    match value {
        AriaCurrent::Page => language.text("página actual", "current page"),
        AriaCurrent::Step => language.text("paso actual", "current step"),
        AriaCurrent::Location => language.text("ubicación actual", "current location"),
        AriaCurrent::Date => language.text("fecha actual", "current date"),
        AriaCurrent::Time => language.text("hora actual", "current time"),
        AriaCurrent::Other => language.text("elemento actual", "current item"),
    }
}

// Finds the declared reason for invalidity.
fn aria_invalid(language: SessionLanguage, value: AriaInvalid) -> &'static str {
    match value {
        AriaInvalid::Value => language.text("valor inválido", "invalid value"),
        AriaInvalid::Grammar => language.text("error de gramática", "grammar error"),
        AriaInvalid::Spelling => language.text("error de ortografía", "spelling error"),
    }
}

// Finds the type of control that opens from focus.
fn aria_popup(language: SessionLanguage, value: AriaPopup) -> &'static str {
    match value {
        AriaPopup::Menu => language.text("abre menú", "opens menu"),
        AriaPopup::List => language.text("abre lista", "opens list"),
        AriaPopup::Tree => language.text("abre árbol", "opens tree"),
        AriaPopup::Grid => language.text("abre cuadrícula", "opens grid"),
        AriaPopup::Dialog => language.text("abre diálogo", "opens dialog"),
    }
}

/// Writes the coordinates that a web cell publishes.
///
/// # Errors
/// The destination rejected the write.
pub fn write_web_cell_position(
    output: &mut impl std::fmt::Write,
    language: SessionLanguage,
    position: domain::TablePosition,
) -> std::fmt::Result {
    let (row, column) = position.coordinates();
    let row_label = language.text("Fila", "Row");
    let column_label = language.text("columna", "column");
    write!(
        output,
        "{row_label} {}, {column_label} {}. ",
        row.saturating_add(1),
        column.saturating_add(1)
    )
}

/// Writes the context change when crossing a document boundary.
///
/// # Errors
/// The destination rejected the write.
pub fn write_web_container(
    output: &mut impl std::fmt::Write,
    language: SessionLanguage,
    container: domain::WebContainer,
    name: Option<&str>,
    entering: bool,
) -> std::fmt::Result {
    let direction = if entering {
        language.text("Entrada a", "Entering")
    } else {
        language.text("Salida de", "Leaving")
    };
    write!(
        output,
        "{direction} {}",
        web_container_name(language, container)
    )?;
    if let Some(name) = name.filter(|name| !name.is_empty()) {
        write!(output, ", {name}")?;
    }
    output.write_str(". ")
}

// Finds the role and the specific type of the landmark.
fn web_container_name(language: SessionLanguage, container: domain::WebContainer) -> &'static str {
    use domain::WebContainer;
    match container {
        WebContainer::List => language.text("lista", "list"),
        WebContainer::Table => language.text("tabla", "table"),
        WebContainer::Quote => language.text("cita", "quote"),
        WebContainer::Form => language.text("formulario", "form"),
        WebContainer::Frame => language.text("marco", "frame"),
        WebContainer::Landmark(kind) => landmark_name(language, kind),
    }
}

// Finds the types that the xml-roles attribute distinguishes.
fn landmark_name(language: SessionLanguage, kind: domain::Landmark) -> &'static str {
    use domain::Landmark;
    match kind {
        Landmark::Banner => language.text("cabecera", "banner"),
        Landmark::Complementary => {
            language.text("contenido complementario", "complementary content")
        }
        Landmark::ContentInfo => language.text("pie de página", "content information"),
        Landmark::Main => language.text("contenido principal", "main content"),
        Landmark::Navigation => language.text("navegación", "navigation"),
        Landmark::Region => language.text("región", "region"),
        Landmark::Search => language.text("búsqueda", "search"),
        Landmark::Generic => language.text("punto de referencia", "landmark"),
    }
}

/// Warns that the document has no other match in the requested direction.
#[must_use]
pub const fn structural_boundary(language: SessionLanguage) -> &'static str {
    language.text(
        "No hay otro elemento de ese tipo.",
        "No other element of that type.",
    )
}

/// Says that a jump found nothing because the page is not fully read yet.
#[must_use]
pub const fn structural_unready(language: SessionLanguage) -> &'static str {
    language.text(
        "La página todavía no terminó de responder.",
        "The page has not finished responding.",
    )
}

/// Announces that the list returns the arrows to the document.
#[must_use]
pub const fn structural_list_closed(language: SessionLanguage) -> &'static str {
    language.text("Lista del documento cerrada.", "Document list closed.")
}

/// Writes a structural match and its position when it comes from a list.
///
/// # Errors
/// The destination rejected the write.
pub fn write_structural_item(
    output: &mut impl std::fmt::Write,
    language: SessionLanguage,
    object: domain::AccessibleObject<'_>,
    position: Option<domain::GroupPosition>,
) -> std::fmt::Result {
    if let Some(object_name) = object.object_name.filter(|name| !name.is_empty()) {
        write!(output, "{object_name}, ")?;
    }
    output.write_str(crate::roles::role_text(language, object.role))?;
    // Announce a link's visited state before its list position.
    if object.role == domain::Role::Link
        && object.states.includes(domain::State::Visited)
        && let Some(state) = crate::states::state_text(language, domain::State::Visited)
    {
        write!(output, ", {state}")?;
    }
    if let Some(position) = position {
        let connector = language.text("de", "of");
        write!(
            output,
            ", {} {connector} {}",
            position.number(),
            position.total()
        )?;
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use domain::PageSummary;

    use super::{SessionLanguage, write_page_summary};

    // A page that could not be counted is not an empty one.
    #[test]
    fn a_page_without_a_summary_says_so() {
        for (partial, said) in [(false, ""), (true, ". The page summary could not be made")] {
            let summary = PageSummary {
                partial,
                ..PageSummary::default()
            };
            let mut text = String::new();
            write_page_summary(&mut text, SessionLanguage::English, &summary).unwrap();
            assert_eq!(text, said);
        }
    }

    // Only a number that agrees with its noun is written in words.
    #[test]
    fn page_counts_agree_with_their_nouns() {
        let summary = PageSummary {
            headings: 11,
            tables: 21,
            links: 1,
            ..PageSummary::default()
        };
        let mut spanish = String::new();
        write_page_summary(&mut spanish, SessionLanguage::Spanish, &summary).unwrap();
        assert_eq!(
            spanish,
            ". Resumen de la página. 11 encabezados, veintiuna tablas, un enlace"
        );
        let mut english = String::new();
        write_page_summary(&mut english, SessionLanguage::English, &summary).unwrap();
        assert_eq!(english, ". Page summary. 11 headings, 21 tables, 1 link");
    }
}
