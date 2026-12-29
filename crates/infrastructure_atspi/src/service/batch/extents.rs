//! Asynchronous query of an object's rectangle, in its window's coordinates.

use accessible_mirror::Extents;
use application_layer::queries::{ExtentsQueries, QueryRefusal, Reply};
use domain::ReferenceObject;
use infrastructure_dbus::{Alignment, MessageText};

use super::individual_query::{EndIndividual, MethodIndividual, RequestIndividual};
use crate::batch::{ArgumentsBatch, ArgumentsGeometry};
use crate::generated::constants::{
    INTERFACE_ORG_A11Y_ATSPI_COMPONENT, METHOD_ORG_A11Y_ATSPI_COMPONENT_GET_EXTENTS,
};
use crate::generated::responses::read_response_org_a11y_atspi_text_get_range_extents;
use crate::service::ServiceMirror;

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
impl ExtentsQueries for ServiceMirror {
    type Question = RequestExtents;

    fn start_extents(
        &mut self,
        request: &mut RequestExtents,
        accessible_object: ReferenceObject<'_>,
    ) -> Result<(), QueryRefusal> {
        self.send_individual(
            &mut request.0,
            accessible_object,
            component_extents_method(),
        )
    }

    fn advance_extents(
        &mut self,
        request: &mut RequestExtents,
    ) -> Result<Reply<Extents>, QueryRefusal> {
        Ok(
            match self.advance_individual(&mut request.0, read_extents)? {
                EndIndividual::InProgress => Reply::Pending,
                EndIndividual::Response(Some(extents)) => Reply::Ready(extents),
                EndIndividual::Response(None) | EndIndividual::Unsuccessful => Reply::Unavailable,
            },
        )
    }

    fn cancel_extents(&mut self, request: &mut RequestExtents) {
        self.cancel_individual(&mut request.0);
    }
}
