//! Swaps the review position with the focus and the AT-SPI cursor.

use application_layer::queries::{
    QueryRefusal, ReviewFocusCall, ReviewFocusQueries, ReviewFocusReply,
};
use domain::ReferenceObject;
use infrastructure_dbus::MessageText;

use crate::batch::{ArgumentsBatch, INTERFACE_PROPERTIES, METHOD_PROPERTIES_GET};
use crate::generated::constants::{
    INTERFACE_ORG_A11Y_ATSPI_COMPONENT, INTERFACE_ORG_A11Y_ATSPI_TEXT,
    METHOD_ORG_A11Y_ATSPI_COMPONENT_GRAB_FOCUS, METHOD_ORG_A11Y_ATSPI_TEXT_SET_CARET_OFFSET,
    PROPERTY_ORG_A11Y_ATSPI_TEXT_CARET_OFFSET,
};
use crate::generated::properties::read_property_org_a11y_atspi_text_caret_offset;
use crate::service::ServiceMirror;

use super::individual_query::{EndIndividual, MethodIndividual, RequestIndividual};

pub struct RequestReviewFocus {
    request: RequestIndividual,
    call: ReviewFocusCall,
}

impl Default for RequestReviewFocus {
    fn default() -> Self {
        Self::new()
    }
}

impl RequestReviewFocus {
    /// Creates a request with no target and no connection in use.
    #[must_use]
    pub fn new() -> Self {
        Self {
            request: RequestIndividual::new(),
            call: ReviewFocusCall::ReadCaret,
        }
    }
}

// Rejects a reply with extra data after the boolean.
fn accepts_change(message: &MessageText<'_>) -> bool {
    let mut body = message.message_body();
    matches!(body.read_boolean(), Ok(true)) && body.remaining() == 0
}

// The Get property returns a variant with a signed offset.
fn read_caret(message: &MessageText<'_>) -> Option<usize> {
    if message.masthead().data_fields.signature_body().bytes() != b"v" {
        return None;
    }
    let mut body = message.message_body();
    let offset = read_property_org_a11y_atspi_text_caret_offset(&mut body).ok()??;
    (body.remaining() == 0).then_some(usize::try_from(offset).ok()?)
}

// Translates the operation to the accessible provider's contract.
fn method_of(call: ReviewFocusCall) -> MethodIndividual<'static> {
    let (interface, member, call_arguments) = match call {
        ReviewFocusCall::ReadCaret => (
            INTERFACE_PROPERTIES,
            METHOD_PROPERTIES_GET,
            ArgumentsBatch::TwoTexts(
                INTERFACE_ORG_A11Y_ATSPI_TEXT,
                PROPERTY_ORG_A11Y_ATSPI_TEXT_CARET_OFFSET,
            ),
        ),
        ReviewFocusCall::GrabFocus => (
            INTERFACE_ORG_A11Y_ATSPI_COMPONENT,
            METHOD_ORG_A11Y_ATSPI_COMPONENT_GRAB_FOCUS,
            ArgumentsBatch::NothingSelected,
        ),
        ReviewFocusCall::SetCaret(offset) => (
            INTERFACE_ORG_A11Y_ATSPI_TEXT,
            METHOD_ORG_A11Y_ATSPI_TEXT_SET_CARET_OFFSET,
            ArgumentsBatch::Integer(offset),
        ),
    };
    MethodIndividual {
        interface,
        member,
        call_arguments,
    }
}

// Accepts only valid positions or a confirmation from the provider.
fn decode(call: ReviewFocusCall, message: &MessageText<'_>) -> ReviewFocusReply {
    if matches!(call, ReviewFocusCall::ReadCaret) {
        return read_caret(message).map_or(ReviewFocusReply::Unavailable, ReviewFocusReply::Caret);
    }
    if message.masthead().data_fields.signature_body().bytes() == b"b" && accepts_change(message) {
        ReviewFocusReply::Adjusted
    } else {
        ReviewFocusReply::Unavailable
    }
}

impl ReviewFocusQueries for ServiceMirror {
    type Question = RequestReviewFocus;

    fn start_review_focus(
        &mut self,
        request: &mut RequestReviewFocus,
        source: ReferenceObject<'_>,
        call: ReviewFocusCall,
    ) -> Result<(), QueryRefusal> {
        self.send_individual(&mut request.request, source, method_of(call))?;
        request.call = call;
        Ok(())
    }

    fn advance_review_focus(
        &mut self,
        request: &mut RequestReviewFocus,
    ) -> Result<ReviewFocusReply, QueryRefusal> {
        let call = request.call;
        let reply =
            self.advance_individual(&mut request.request, |message| decode(call, message))?;
        Ok(match reply {
            EndIndividual::InProgress => ReviewFocusReply::Pending,
            EndIndividual::Response(reply) => reply,
            EndIndividual::Unsuccessful => ReviewFocusReply::Unavailable,
        })
    }

    fn cancel_review_focus(&mut self, request: &mut RequestReviewFocus) {
        self.cancel_individual(&mut request.request);
    }
}
