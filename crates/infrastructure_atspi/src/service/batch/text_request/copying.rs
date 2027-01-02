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
        let (range, is_wide) = place_of(text, search_query)?;
        (text, range, is_wide)
    };
    // what is left after the answer says that it is not this one
    if reader.remaining() > 0 {
        return None;
    }
    let (text, range, is_wide) = copied;
    destination.clear();
    // The fixed buffer truncates at a character boundary and marks the truncation.
    let _ = std::fmt::Write::write_str(destination, text);
    Some((range, is_wide))
}

// The range of a text whose answer does not tell it, and whether some characters take two places.
fn place_of(text: &str, search_query: QueryText) -> Option<((i32, i32), bool)> {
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
    Some(((start, end), is_wide))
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

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use domain::TextGranularity;

    use super::super::super::individual_query::test_suite::answer;
    use super::*;

    // A number that the signature does not tell makes the whole answer another one.
    #[test]
    fn an_answer_with_something_left_is_not_a_text() {
        let whole = QueryText::Whole;
        let fragment = QueryText::Fragment(0, TextGranularity::Sentence);
        for (query, signature) in [(whole, "s"), (fragment, "sii")] {
            for has_more in [false, true] {
                let bytes = answer(signature, None, |body| {
                    body.write_string("Hola.").unwrap();
                    for number in [0, 5].into_iter().take(signature.len() - 1) {
                        body.write_i32(number).unwrap();
                    }
                    if has_more {
                        body.write_i32(9).unwrap();
                    }
                });
                let message = MessageText::decode_message(&bytes).unwrap();
                let mut text = TextFixed::<64>::new();
                let _ = std::fmt::Write::write_str(&mut text, "before");
                let copied = copy_text(&message, query, &mut text);
                let expected = (!has_more).then_some(((0, 5), false));
                assert_eq!(copied, expected, "{signature}");
                let kept = if has_more { "before" } else { "Hola." };
                assert_eq!(text.as_str(), kept);
            }
        }
    }
}
