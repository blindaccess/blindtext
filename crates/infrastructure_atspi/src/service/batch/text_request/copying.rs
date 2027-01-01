//! Takes the text of an answer, with the places that it has in the application.

use domain::TextFixed;
use infrastructure_dbus::MessageText;

use super::super::selection_text::walk::{counts_in_utf16, width};
use super::query::QueryText;
use crate::generated::responses::{
    read_response_org_a11y_atspi_text_get_string_at_offset,
    read_response_org_a11y_atspi_text_get_text,
};

/// Copies the reply's text into the fixed buffer and returns the range it occupies, and whether some
/// characters take two places; `None` if the reply does not carry a valid text.
pub(super) fn copy_text<const N: usize>(
    correspondence: &MessageText<'_>,
    search_query: QueryText,
    destination: &mut TextFixed<N>,
) -> Option<((i32, i32), bool)> {
    if !has_text_type(correspondence, search_query) {
        return None;
    }
    let mut reader = correspondence.message_body();
    let copied = if let QueryText::Fragment(..) = search_query {
        let (text, start, end) =
            read_response_org_a11y_atspi_text_get_string_at_offset(&mut reader).ok()?;
        let is_wide = is_wide(text, start, end);
        (text, (start, end), is_wide)
    } else {
        let (text,) = read_response_org_a11y_atspi_text_get_text(&mut reader).ok()?;
        let (start, is_wide) = match search_query {
            QueryText::AtCaret(_) => return None,
            QueryText::CharacterLiteral(offset) => (offset, false),
            QueryText::Between(start, end) => (start, is_wide(text, start, end)),
            QueryText::Fragment(..) | QueryText::Whole => (0, false),
        };
        let length = text
            .chars()
            .map(|character| width(character, is_wide))
            .sum::<usize>();
        let end = start.checked_add(i32::try_from(length).ok()?)?;
        (text, (start, end), is_wide)
    };
    let (text, range, is_wide) = copied;
    destination.clear();
    // The fixed buffer truncates at a character boundary and marks the truncation.
    let _ = std::fmt::Write::write_str(destination, text);
    Some((range, is_wide))
}

// Tell whether an answer has what was asked, and nothing else.
fn has_text_type(correspondence: &MessageText<'_>, search_query: QueryText) -> bool {
    let expected: &[u8] = match search_query {
        QueryText::Fragment(..) => b"sii",
        _ => b"s",
    };
    let signature = correspondence.masthead().data_fields.signature_body();
    signature.bytes() == expected
}

// Tell whether a text fills its range only if some characters take two places.
fn is_wide(text: &str, start: i32, end: i32) -> bool {
    usize::try_from(end.saturating_sub(start)).is_ok_and(|places| counts_in_utf16(text, places))
}
