//! Swaps the review position with the focus and the AT-SPI cursor.

use infrastructure_dbus::MessageText;

use crate::batch::{ArgumentsBatch, INTERFACE_PROPERTIES, METHOD_PROPERTIES_GET};
use crate::generated::constants::{
    INTERFACE_ORG_A11Y_ATSPI_COMPONENT, INTERFACE_ORG_A11Y_ATSPI_TEXT,
    METHOD_ORG_A11Y_ATSPI_COMPONENT_GRAB_FOCUS, METHOD_ORG_A11Y_ATSPI_TEXT_SET_CARET_OFFSET,
    PROPERTY_ORG_A11Y_ATSPI_TEXT_CARET_OFFSET,
};
use crate::generated::properties::read_property_org_a11y_atspi_text_caret_offset;
use crate::input_event::ReferenceObject;
use crate::service::{ErrorService, ServiceMirror};

use super::individual_query::{EndIndividual, MethodIndividual, RequestIndividual};

#[derive(Clone, Copy)]
pub enum ReviewFocusCall {
    ReadCaret,
    GrabFocus,
    SetCaret(i32),
}

pub enum ReviewFocusReply {
    Pending,
    Adjusted,
    Caret(usize),
    Unavailable,
}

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

impl ReviewFocusCall {
    // Translates the operation to the accessible provider's contract.
    fn method(self) -> MethodIndividual<'static> {
        let (interface, member, call_arguments) = match self {
            Self::ReadCaret => (
                INTERFACE_PROPERTIES,
                METHOD_PROPERTIES_GET,
                ArgumentsBatch::TwoTexts(
                    INTERFACE_ORG_A11Y_ATSPI_TEXT,
                    PROPERTY_ORG_A11Y_ATSPI_TEXT_CARET_OFFSET,
                ),
            ),
            Self::GrabFocus => (
                INTERFACE_ORG_A11Y_ATSPI_COMPONENT,
                METHOD_ORG_A11Y_ATSPI_COMPONENT_GRAB_FOCUS,
                ArgumentsBatch::NothingSelected,
            ),
            Self::SetCaret(offset) => (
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
    fn decode(self, message: &MessageText<'_>) -> ReviewFocusReply {
        if matches!(self, Self::ReadCaret) {
            return read_caret(message)
                .map_or(ReviewFocusReply::Unavailable, ReviewFocusReply::Caret);
        }
        if message.masthead().data_fields.signature_body().bytes() == b"b"
            && accepts_change(message)
        {
            ReviewFocusReply::Adjusted
        } else {
            ReviewFocusReply::Unavailable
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

impl ServiceMirror {
    /// Starts the operation without waiting for the reply.
    /// # Errors
    /// The provider disappeared or the connection rejected the call.
    pub fn start_review_focus(
        &mut self,
        request: &mut RequestReviewFocus,
        source: ReferenceObject<'_>,
        call: ReviewFocusCall,
    ) -> Result<(), ErrorService> {
        self.send_individual(&mut request.request, source, call.method())?;
        request.call = call;
        Ok(())
    }

    /// Collects the result without blocking the reader loop.
    /// # Errors
    /// The connection failed while waiting for the provider.
    pub fn advance_review_focus(
        &mut self,
        request: &mut RequestReviewFocus,
    ) -> Result<ReviewFocusReply, ErrorService> {
        let call = request.call;
        let reply =
            self.advance_individual(&mut request.request, |message| call.decode(message))?;
        Ok(match reply {
            EndIndividual::InProgress => ReviewFocusReply::Pending,
            EndIndividual::Response(reply) => reply,
            EndIndividual::Unsuccessful => ReviewFocusReply::Unavailable,
        })
    }

    /// Cancels a pending reply when closing or changing review.
    pub fn cancel_review_focus(&mut self, request: &mut RequestReviewFocus) {
        self.cancel_individual(&mut request.request);
    }
}
