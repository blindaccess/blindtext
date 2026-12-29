//! Bounded text-selection queries on the focused object.

use std::cmp::Ordering;
use std::fmt::Write as _;
use std::time::Instant;

use domain::{RangeText, TextFixed};
use infrastructure_dbus::MessageText;

use super::individual_query::{EndIndividual, MethodIndividual, RequestIndividual};
use super::selection_document::{SelectionDocument, read_selection_document};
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
use crate::input_event::ReferenceObject;
use crate::service::{ErrorService, ServiceMirror};

mod objects;
pub(in crate::service::batch) mod walk;
use objects::ObjectsOfSelection;
pub use walk::SelectionDifference;

#[derive(Clone, Copy)]
pub enum QuerySelectionText {
    DocumentText,
    Quantity,
    FirstRange,
    /// The text of a range as it is, with a mark in the place of each object.
    Content(RangeText),
    /// The text of a range. If it has objects, that of the whole selection, object by object.
    Selected {
        asked: RangeText,
        whole: RangeText,
    },
    /// The text of a selection, object by object.
    Objects(RangeText),
}

impl QuerySelectionText {
    fn method(self) -> Result<MethodIndividual<'static>, SelectionStartError> {
        let (member, call_arguments) = match self {
            Self::DocumentText => {
                return Ok(MethodIndividual {
                    interface: INTERFACE_ORG_A11Y_ATSPI_DOCUMENT,
                    member: METHOD_ORG_A11Y_ATSPI_DOCUMENT_GET_TEXT_SELECTIONS,
                    call_arguments: ArgumentsBatch::NothingSelected,
                });
            }
            Self::Quantity => (
                METHOD_ORG_A11Y_ATSPI_TEXT_GET_NSELECTIONS,
                ArgumentsBatch::NothingSelected,
            ),
            Self::FirstRange => (
                METHOD_ORG_A11Y_ATSPI_TEXT_GET_SELECTION,
                ArgumentsBatch::Integer(0),
            ),
            Self::Content(range_extent)
            | Self::Objects(range_extent)
            | Self::Selected {
                asked: range_extent,
                ..
            } => {
                let startup_state = i32::try_from(range_extent.startup_state())
                    .map_err(|_| SelectionStartError::RangeOutsideOfAtspi)?;
                let end_point = i32::try_from(range_extent.end_point())
                    .map_err(|_| SelectionStartError::RangeOutsideOfAtspi)?;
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
}

#[derive(Debug, thiserror::Error)]
pub enum SelectionStartError {
    #[error("el rango de texto no entra en un desplazamiento de AT-SPI")]
    RangeOutsideOfAtspi,
    #[error(transparent)]
    Service(#[from] ErrorService),
}

impl SelectionStartError {
    /// Whether the question was not sent only because too many others wait for their answer.
    #[must_use]
    pub const fn lacks_room(&self) -> bool {
        matches!(self, Self::Service(error) if error.lacks_room())
    }
}

pub enum StateSelectionText {
    InProgress,
    DocumentText(SelectionDocument),
    Quantity(u32),
    ValueRange(RangeText),
    Content,
    Unsuccessful,
}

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

    /// Whether the last text is only a part of what was asked.
    #[must_use]
    pub const fn is_short(&self) -> bool {
        self.is_short || self.objects.is_finished && self.objects.walk.is_partial
    }

    /// What changed since the remembered selection, if the last answer read objects.
    #[must_use]
    pub fn difference(&self) -> Option<SelectionDifference> {
        self.objects
            .is_finished
            .then(|| self.objects.walk.difference())
    }

    /// When the reading of the objects of a selection ends, if it is going on.
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        self.objects.is_active().then_some(self.objects.deadline)
    }

    /// Compares the next selection with the one that was just read.
    pub fn remember(&mut self) {
        self.objects.walk.remember();
    }

    /// Compares the next selection with this range of the focus, which has no objects.
    pub fn compare_with(&mut self, range: Option<RangeText>) {
        self.objects.walk.plain = range;
    }

    /// Whether the remembered selection goes into objects.
    #[must_use]
    pub fn is_inside(&self) -> bool {
        self.objects.walk.is_inside
    }

    /// Characters of the remembered selection, if all of it could be read.
    #[must_use]
    pub fn known_total(&self) -> Option<usize> {
        self.objects.walk.known_total()
    }

    /// Forgets the remembered selection.
    pub fn forget(&mut self) {
        self.objects.walk.forget();
    }
}

impl ServiceMirror {
    /// Starts the query without blocking.
    ///
    /// # Errors
    /// The range does not fit in AT-SPI or the query could not be sent.
    pub fn start_selection_text(
        &mut self,
        request: &mut RequestSelectionText,
        accessible_object: ReferenceObject<'_>,
        search_query: QuerySelectionText,
    ) -> Result<(), SelectionStartError> {
        self.cancel_selection_text(request);
        request.search_query = search_query;
        request.is_short = false;
        request.bus.clear();
        request.file_path.clear();
        let _ = request.bus.write_str(accessible_object.sender);
        let _ = request.file_path.write_str(accessible_object.file_path);
        if let QuerySelectionText::Objects(range) = search_query {
            self.start_objects(request, range);
            return Ok(());
        }
        self.send_individual(
            &mut request.individual,
            accessible_object,
            search_query.method()?,
        )?;
        Ok(())
    }

    /// Collects the reply. Writes the content into a caller buffer.
    ///
    /// # Errors
    /// The D-Bus loop was closed.
    pub fn advance_selection_text<const N: usize>(
        &mut self,
        request: &mut RequestSelectionText,
        spoken_text: &mut TextFixed<N>,
    ) -> Result<StateSelectionText, ErrorService> {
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

    // Read the answer about the object that was asked.
    fn collect_selection<const N: usize>(
        &mut self,
        request: &mut RequestSelectionText,
        spoken_text: &mut TextFixed<N>,
    ) -> Result<StateSelectionText, ErrorService> {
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

    /// Discards the reply of a previous focus or selection.
    pub fn cancel_selection_text(&mut self, request: &mut RequestSelectionText) {
        self.cancel_objects(&mut request.objects);
        self.cancel_individual(&mut request.individual);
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
