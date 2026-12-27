//! Texts of the notification history.

use std::fmt::{self, Write};

use crate::language::SessionLanguage;

/// The states without a notification selected to read.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HistoryBoundary {
    Empty,
    First,
    Last,
    Closed,
}

/// Writes the history state in the session language.
///
/// # Errors
/// The destination did not accept the text.
pub fn write_history_boundary(
    destination: &mut impl Write,
    boundary: HistoryBoundary,
    language: SessionLanguage,
) -> fmt::Result {
    let text = match (boundary, language) {
        (HistoryBoundary::Empty, SessionLanguage::Spanish) => "Sin notificaciones.",
        (HistoryBoundary::First, SessionLanguage::Spanish) => "Primera notificación.",
        (HistoryBoundary::Last, SessionLanguage::Spanish) => "Última notificación.",
        (HistoryBoundary::Empty, SessionLanguage::English) => "No notifications.",
        (HistoryBoundary::First, SessionLanguage::English) => "First notification.",
        (HistoryBoundary::Last, SessionLanguage::English) => "Last notification.",
        (HistoryBoundary::Closed, SessionLanguage::Spanish) => "Lista de notificaciones cerrada.",
        (HistoryBoundary::Closed, SessionLanguage::English) => "Notification list closed.",
    };
    destination.write_str(text)
}

/// Announces that the list was opened and how many notices it contains.
///
/// # Errors
/// The destination did not accept the text.
pub fn write_list_opened(
    destination: &mut impl Write,
    total: usize,
    language: SessionLanguage,
) -> fmt::Result {
    let title = language.text("Notificaciones", "Notifications");
    let name = if total == 1 {
        language.text("aviso", "notification")
    } else {
        language.text("avisos", "notifications")
    };
    write!(destination, "{title}. ")?;
    crate::numbers::write_count(destination, total, false, language)?;
    write!(destination, " {name}. ")
}

/// Writes the position of a notice within the list.
///
/// # Errors
/// The destination did not accept the text.
pub fn write_history_position(
    destination: &mut impl Write,
    position: usize,
    total: usize,
    language: SessionLanguage,
) -> fmt::Result {
    let of = language.text("de", "of");
    write!(destination, "{position} {of} {total}. ")
}
