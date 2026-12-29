//! Asynchronous query of an object's rectangle, in its window's coordinates.

use infrastructure_dbus::{Alignment, MessageText};

use super::individual_query::{EndIndividual, MethodIndividual, RequestIndividual};
use crate::batch::{ArgumentsBatch, ArgumentsGeometry};
use crate::generated::constants::{
    INTERFACE_ORG_A11Y_ATSPI_COMPONENT, METHOD_ORG_A11Y_ATSPI_COMPONENT_GET_EXTENTS,
};
use crate::generated::responses::read_response_org_a11y_atspi_text_get_range_extents;
use crate::input_event::ReferenceObject;
use crate::mirror::Extents;
use crate::service::{ErrorService, ServiceMirror};

/// State of a rectangle request.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StateExtents {
    InProgress,
    Completed(Extents),
    Unsuccessful,
}

/// Reusable storage for a rectangle request.
pub struct RequestExtents(RequestIndividual);

impl Default for RequestExtents {
    fn default() -> Self {
        Self::new()
    }
}

impl RequestExtents {
    /// Creates an empty request.
    #[must_use]
    pub fn new() -> Self {
        Self(RequestIndividual::new())
    }
}

impl ServiceMirror {
    /// Requests `Component.GetExtents` in window coordinates, without waiting for the reply.
    ///
    /// # Errors
    /// The application is not registered or the request could not be sent.
    pub fn start_extents(
        &mut self,
        request: &mut RequestExtents,
        accessible_object: ReferenceObject<'_>,
    ) -> Result<(), ErrorService> {
        self.send_individual(
            &mut request.0,
            accessible_object,
            component_extents_method(),
        )
    }

    /// Collects the rectangle without blocking.
    ///
    /// # Errors
    /// The connection loop was closed.
    pub fn advance_extents(
        &mut self,
        request: &mut RequestExtents,
    ) -> Result<StateExtents, ErrorService> {
        Ok(
            match self.advance_individual(&mut request.0, read_extents)? {
                EndIndividual::InProgress => StateExtents::InProgress,
                EndIndividual::Response(Some(extents)) => StateExtents::Completed(extents),
                EndIndividual::Response(None) | EndIndividual::Unsuccessful => {
                    StateExtents::Unsuccessful
                }
            },
        )
    }

    /// Cancels the question and leaves out its later answers.
    pub fn cancel_extents(&mut self, request: &mut RequestExtents) {
        self.cancel_individual(&mut request.0);
    }
}

// Asks for coordinates relative to the window in Component.GetExtents.
pub(super) fn component_extents_method() -> MethodIndividual<'static> {
    MethodIndividual {
        interface: INTERFACE_ORG_A11Y_ATSPI_COMPONENT,
        member: METHOD_ORG_A11Y_ATSPI_COMPONENT_GET_EXTENTS,
        call_arguments: ArgumentsBatch::Geometry(ArgumentsGeometry::Pane),
    }
}

// Reads the exact tuple of four integers from the reply.
pub(super) fn read_extents(correspondence: &MessageText<'_>) -> Option<Extents> {
    if correspondence
        .masthead()
        .data_fields
        .signature_body()
        .bytes()
        != b"(iiii)"
    {
        return None;
    }
    let mut message_body = correspondence.message_body();
    message_body.line_up(Alignment::Eight).ok()?;
    let (x, y, width, height) =
        read_response_org_a11y_atspi_text_get_range_extents(&mut message_body).ok()?;
    (message_body.remaining() == 0).then_some(Extents {
        x,
        y,
        width,
        height,
    })
}
