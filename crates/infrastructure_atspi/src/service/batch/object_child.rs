//! Queries a single child when the browser does not yet know its reference.

use std::fmt::Write as _;

use domain::TextFixed;
use infrastructure_dbus::{Amount, List, MessageText};

use crate::batch::{ArgumentsBatch, reference};
use crate::generated::constants::{
    INTERFACE_ORG_A11Y_ATSPI_ACCESSIBLE, METHOD_ORG_A11Y_ATSPI_ACCESSIBLE_GET_CHILD_AT_INDEX,
    METHOD_ORG_A11Y_ATSPI_ACCESSIBLE_GET_CHILDREN,
};
use crate::input_event::ReferenceObject;
use crate::mirror::PATH_NULL;
use crate::service::{ErrorService, ServiceMirror};

use super::CAPACITY_REFERENCE;
use super::hyperlink::read_path;
use super::individual_query::{EndIndividual, MethodIndividual, RequestIndividual};

// Accept any object path, because GTK4 publishes its own instead of the AT-SPI prefix.
pub(super) fn names_object(path: &str) -> bool {
    path.starts_with('/') && path != PATH_NULL
}

// Describes the request for all of the object's children.
pub(super) const fn children_method() -> MethodIndividual<'static> {
    MethodIndividual {
        interface: INTERFACE_ORG_A11Y_ATSPI_ACCESSIBLE,
        member: METHOD_ORG_A11Y_ATSPI_ACCESSIBLE_GET_CHILDREN,
        call_arguments: ArgumentsBatch::NothingSelected,
    }
}

// Address one child without materializing its siblings.
pub(super) const fn child_method(index: i32) -> MethodIndividual<'static> {
    MethodIndividual {
        interface: INTERFACE_ORG_A11Y_ATSPI_ACCESSIBLE,
        member: METHOD_ORG_A11Y_ATSPI_ACCESSIBLE_GET_CHILD_AT_INDEX,
        call_arguments: ArgumentsBatch::Integer(index),
    }
}

// Copies the full paths from the same emitter and indicates whether others remain.
pub(super) fn copy_children(
    message: &MessageText<'_>,
    sender: &str,
    paths: &mut [TextFixed<CAPACITY_REFERENCE>],
) -> Option<bool> {
    let children = child_references(message)?;
    let mut count = 0;
    let mut incomplete = false;
    for (index, child) in children.enumerate() {
        if index == paths.len() {
            return Some(true);
        }
        let (bus, path) = reference(child.ok()?)?;
        if bus == sender && path.len() <= CAPACITY_REFERENCE && names_object(path) {
            paths[count].write_str(path).ok()?;
            count += 1;
        } else {
            incomplete = true;
        }
    }
    Some(incomplete)
}

// Checks the type of the GetChildren reply.
fn child_references<'a>(message: &MessageText<'a>) -> Option<List<'a>> {
    if message.masthead().data_fields.signature_body().bytes() != b"a(so)" {
        return None;
    }
    match message.input_values().next()?.ok()? {
        Amount::List(children) => Some(children),
        _ => None,
    }
}

pub enum ObjectChildReply {
    Pending,
    Found,
    /// The object has no such child.
    Nothing,
    Unavailable,
}

pub struct RequestObjectChild(RequestIndividual);

impl RequestObjectChild {
    /// Prepares a query with no active connection.
    #[must_use]
    pub fn new_item() -> Self {
        Self(RequestIndividual::new_item())
    }
}

impl ServiceMirror {
    /// Requests the child of a known parent.
    /// # Errors
    /// The application disappeared or the bus rejected the request.
    pub fn start_object_child(
        &mut self,
        request: &mut RequestObjectChild,
        parent: ReferenceObject<'_>,
        index: i32,
    ) -> Result<(), ErrorService> {
        self.send_individual(&mut request.0, parent, child_method(index))
    }

    /// Copies a reference that stays within the parent's application.
    /// # Errors
    /// The connection closed during the query.
    pub fn advance_object_child(
        &mut self,
        request: &mut RequestObjectChild,
        bus: &str,
        path: &mut TextFixed<CAPACITY_REFERENCE>,
    ) -> Result<ObjectChildReply, ErrorService> {
        let end =
            self.advance_individual(&mut request.0, |message| read_path(message, bus, path))?;
        Ok(match end {
            EndIndividual::InProgress => ObjectChildReply::Pending,
            EndIndividual::Response(Some(true)) => ObjectChildReply::Found,
            EndIndividual::Response(Some(false)) => ObjectChildReply::Nothing,
            // GTK 4 refuses to give a child that does not exist.
            EndIndividual::Unsuccessful if request.0.is_refused() => ObjectChildReply::Nothing,
            _ => ObjectChildReply::Unavailable,
        })
    }

    /// Cancels the query of a target replaced by another shortcut.
    pub fn cancel_object_child(&mut self, request: &mut RequestObjectChild) {
        self.cancel_individual(&mut request.0);
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    #[test]
    fn accepts_gtk4_paths_and_rejects_the_null_object() {
        for (path, expected) in [
            ("/org/a11y/atspi/accessible/12", true),
            ("/org/example/App/a11y/2f1c_9d", true),
            ("/org/a11y/atspi/null", false),
            ("", false),
        ] {
            assert_eq!(names_object(path), expected, "{path}");
        }
    }
}
