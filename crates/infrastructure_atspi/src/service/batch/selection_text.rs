//! Bounded text-selection queries on the focused object.

use application_layer::queries::{
    AskedSelection, QueryRefusal, QuerySelectionText, SelectionDifference, SelectionQueries,
    StateSelectionText,
};
use std::cmp::Ordering;
use std::fmt::Write as _;
use std::time::Instant;

use domain::{RangeText, ReferenceObject, Role, TextFixed};
use infrastructure_dbus::MessageText;

use super::individual_query::{EndIndividual, MethodIndividual, RequestIndividual};
use super::selection_document::read_selection_document;
use crate::batch::ArgumentsBatch;
use crate::generated::constants::{
    INTERFACE_ORG_A11Y_ATSPI_DOCUMENT, INTERFACE_ORG_A11Y_ATSPI_TEXT,
    METHOD_ORG_A11Y_ATSPI_DOCUMENT_GET_TEXT_SELECTIONS, METHOD_ORG_A11Y_ATSPI_TEXT_GET_NSELECTIONS,
    METHOD_ORG_A11Y_ATSPI_TEXT_GET_SELECTION, METHOD_ORG_A11Y_ATSPI_TEXT_GET_TEXT,
};
use crate::generated::responses::{
    read_response_org_a11y_atspi_text_get_nselections,
    read_response_org_a11y_atspi_text_get_selection, read_response_org_a11y_atspi_text_get_text,
};
use crate::service::ServiceMirror;

mod objects;
pub(in crate::service::batch) mod walk;
use objects::ObjectsOfSelection;

pub struct RequestSelectionText {
    individual: RequestIndividual,
    search_query: QuerySelectionText,
    bus: TextFixed<{ super::CAPACITY_REFERENCE }>,
    file_path: TextFixed<{ super::CAPACITY_REFERENCE }>,
    objects: Box<ObjectsOfSelection>,
    /// The last text has fewer characters than those that were asked.
    is_short: bool,
}

impl Default for RequestSelectionText {
    fn default() -> Self {
        Self::new()
    }
}

// Forms the call of each question.
pub(super) fn method_of(
    search: QuerySelectionText,
) -> Result<MethodIndividual<'static>, QueryRefusal> {
    let (member, call_arguments) = match search {
        QuerySelectionText::DocumentText => {
            return Ok(MethodIndividual {
                interface: INTERFACE_ORG_A11Y_ATSPI_DOCUMENT,
                member: METHOD_ORG_A11Y_ATSPI_DOCUMENT_GET_TEXT_SELECTIONS,
                call_arguments: ArgumentsBatch::NothingSelected,
            });
        }
        QuerySelectionText::Quantity => (
            METHOD_ORG_A11Y_ATSPI_TEXT_GET_NSELECTIONS,
            ArgumentsBatch::NothingSelected,
        ),
        QuerySelectionText::FirstRange => (
            METHOD_ORG_A11Y_ATSPI_TEXT_GET_SELECTION,
            ArgumentsBatch::Integer(0),
        ),
        QuerySelectionText::Content(range_extent)
        | QuerySelectionText::Objects(range_extent)
        | QuerySelectionText::Selected {
            asked: range_extent,
            ..
        } => {
            let startup_state =
                i32::try_from(range_extent.start()).map_err(|_| QueryRefusal::Impossible)?;
            let end_point =
                i32::try_from(range_extent.end()).map_err(|_| QueryRefusal::Impossible)?;
            (
                METHOD_ORG_A11Y_ATSPI_TEXT_GET_TEXT,
                ArgumentsBatch::RangeText(startup_state, end_point),
            )
        }
    };
    Ok(MethodIndividual {
        interface: INTERFACE_ORG_A11Y_ATSPI_TEXT,
        member,
        call_arguments,
    })
}

impl RequestSelectionText {
    #[must_use]
    pub fn new() -> Self {
        Self {
            individual: RequestIndividual::new(),
            search_query: QuerySelectionText::Quantity,
            bus: TextFixed::new(),
            file_path: TextFixed::new(),
            objects: Box::new(ObjectsOfSelection::new()),
            is_short: false,
        }
    }
}

impl AskedSelection for RequestSelectionText {
    fn is_short(&self) -> bool {
        self.is_short || self.objects.is_finished && self.objects.walk.is_partial
    }

    fn difference(&self) -> Option<SelectionDifference> {
        self.objects
            .is_finished
            .then(|| self.objects.walk.difference())
    }

    fn deadline(&self) -> Option<Instant> {
        self.objects.is_active().then_some(self.objects.deadline)
    }

    fn remember(&mut self) {
        self.objects.walk.remember();
    }

    fn compare_with(&mut self, range: Option<RangeText>) {
        self.objects.walk.plain = range;
    }

    fn is_inside(&self) -> bool {
        self.objects.walk.is_inside
    }

    fn known_total(&self) -> Option<usize> {
        self.objects.walk.known_total()
    }

    fn forget(&mut self) {
        self.objects.walk.forget();
    }
}

impl SelectionQueries for ServiceMirror {
    type Question = RequestSelectionText;

    fn start_selection_text(
        &mut self,
        request: &mut RequestSelectionText,
        accessible_object: ReferenceObject<'_>,
        search_query: QuerySelectionText,
    ) -> Result<(), QueryRefusal> {
        self.cancel_selection_text(request);
        request.search_query = search_query;
        request.is_short = false;
        request.bus.clear();
        request.file_path.clear();
        let _ = request.bus.write_str(accessible_object.sender);
        let _ = request.file_path.write_str(accessible_object.path);
        if let QuerySelectionText::Objects(range) = search_query {
            self.start_objects(request, range);
            return Ok(());
        }
        self.send_individual(
            &mut request.individual,
            accessible_object,
            method_of(search_query)?,
        )?;
        Ok(())
    }

    fn advance_selection_text<const N: usize>(
        &mut self,
        request: &mut RequestSelectionText,
        spoken_text: &mut TextFixed<N>,
    ) -> Result<StateSelectionText, QueryRefusal> {
        if request.objects.is_active() {
            return self.advance_objects(request, spoken_text);
        }
        let state = self.collect_selection(request, spoken_text)?;
        if let QuerySelectionText::Selected { whole, .. } = request.search_query
            && matches!(state, StateSelectionText::Content)
            && spoken_text.as_str().contains(super::OBJECT_REPLACEMENT)
            && self.has_text_of_objects(request.bus.as_str(), request.file_path.as_str())
        {
            self.start_objects(request, whole);
            return Ok(StateSelectionText::InProgress);
        }
        Ok(state)
    }

    fn cancel_selection_text(&mut self, request: &mut RequestSelectionText) {
        self.cancel_objects(&mut request.objects);
        self.cancel_individual(&mut request.individual);
    }

    fn has_text_of_objects(&self, bus: &str, file_path: &str) -> bool {
        self.has_text_of_objects(bus, file_path)
    }
}

impl ServiceMirror {
    // Read the answer about the object that was asked.
    fn collect_selection<const N: usize>(
        &mut self,
        request: &mut RequestSelectionText,
        spoken_text: &mut TextFixed<N>,
    ) -> Result<StateSelectionText, QueryRefusal> {
        let search_query = request.search_query;
        let bus = request.bus.as_str();
        let is_short = &mut request.is_short;
        let end_point = self.advance_individual(&mut request.individual, |correspondence| {
            if matches!(search_query, QuerySelectionText::DocumentText) {
                read_selection_document(correspondence, bus).map(StateSelectionText::DocumentText)
            } else {
                read_response(correspondence, search_query, (spoken_text, is_short))
            }
        })?;
        Ok(match end_point {
            EndIndividual::InProgress => StateSelectionText::InProgress,
            EndIndividual::Response(Some(response)) => response,
            EndIndividual::Response(None) | EndIndividual::Unsuccessful => {
                StateSelectionText::Unsuccessful
            }
        })
    }
}

fn read_response<const N: usize>(
    correspondence: &MessageText<'_>,
    search_query: QuerySelectionText,
    (spoken_text, is_short): (&mut TextFixed<N>, &mut bool),
) -> Option<StateSelectionText> {
    match search_query {
        QuerySelectionText::Quantity if signature_of(correspondence) == b"i" => {
            let mut message_body = correspondence.message_body();
            let (quantity,) =
                read_response_org_a11y_atspi_text_get_nselections(&mut message_body).ok()?;
            Some(StateSelectionText::Quantity(u32::try_from(quantity).ok()?))
        }
        QuerySelectionText::FirstRange => range_of(correspondence)
            .filter(|range| !range.is_empty_value())
            .map(StateSelectionText::ValueRange),
        QuerySelectionText::Content(asked) | QuerySelectionText::Selected { asked, .. } => {
            let contents_value = text_of(correspondence)?;
            *is_short = match measure(contents_value, asked.sequence_length()) {
                Ordering::Greater => return None,
                length => length == Ordering::Less,
            };
            spoken_text.clear();
            let _ = spoken_text.write_str(contents_value);
            Some(StateSelectionText::Content)
        }
        _ => None,
    }
}

// Compare a text with the characters that were asked. Some applications count those outside the
// basic plane as two, and it has to be whole in one of both ways.
fn measure(text: &str, asked: usize) -> Ordering {
    if text.encode_utf16().count() == asked {
        return Ordering::Equal;
    }
    text.chars().count().cmp(&asked)
}

fn signature_of<'a>(message: &MessageText<'a>) -> &'a [u8] {
    message.masthead().data_fields.signature_body().bytes()
}

fn text_of<'a>(message: &MessageText<'a>) -> Option<&'a str> {
    if signature_of(message) != b"s" {
        return None;
    }
    let (text,) = read_response_org_a11y_atspi_text_get_text(&mut message.message_body()).ok()?;
    Some(text)
}

// Links, images and formatted words go on in the same line.
fn is_line(role: Role) -> bool {
    !matches!(
        role,
        Role::Link
            | Role::TextStatic
            | Role::TextContent
            | Role::AccessibleImage
            | Role::Subscript
            | Role::Superscript
            | Role::TextInserted
            | Role::TextDeleted
            | Role::Highlighted
            | Role::Suggestion
    )
}

// The selected part of an object, which may be empty.
fn range_of(message: &MessageText<'_>) -> Option<RangeText> {
    if signature_of(message) != b"ii" {
        return None;
    }
    let (start, end) =
        read_response_org_a11y_atspi_text_get_selection(&mut message.message_body()).ok()?;
    let end = usize::try_from(end).ok()?;
    RangeText::new(usize::try_from(start).ok()?, end, end).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    // An application may give more than the selection, or only its beginning.
    #[test]
    fn a_text_is_compared_with_the_selection() {
        for (text, asked, expected) in [
            ("cat", 3, Ordering::Equal),
            ("cat dog", 3, Ordering::Greater),
            ("ca", 3, Ordering::Less),
            ("ñan", 3, Ordering::Equal),
            ("a😀", 3, Ordering::Equal),
            ("a😀", 2, Ordering::Equal),
        ] {
            assert_eq!(measure(text, asked), expected, "{text}");
        }
    }
}
