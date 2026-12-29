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
use super::individual_query::{EndIndividual, MethodIndividual, RequestIndividual, only_value};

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

// What became of the children of an answer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct CopiedChildren {
    /// Some child had no place.
    pub(super) lacks_place: bool,
    /// Some reference is null, or is of another application.
    has_strange: bool,
}

impl CopiedChildren {
    // Whether every child was copied.
    pub(super) const fn is_whole(self) -> bool {
        !self.lacks_place && !self.has_strange
    }
}

// Copies the full paths from the same emitter, while there is place for them.
pub(super) fn copy_children(
    message: &MessageText<'_>,
    sender: &str,
    paths: &mut [TextFixed<CAPACITY_REFERENCE>],
) -> Option<CopiedChildren> {
    let children = child_references(message)?;
    let mut count = 0;
    let mut copied = CopiedChildren::default();
    for child in children {
        let (bus, path) = reference(child.ok()?)?;
        if bus != sender || path.len() > CAPACITY_REFERENCE || !names_object(path) {
            copied.has_strange = true;
            continue;
        }
        let Some(place) = paths.get_mut(count) else {
            copied.lacks_place = true;
            break;
        };
        place.write_str(path).ok()?;
        count += 1;
    }
    Some(copied)
}

// Checks the type of the GetChildren reply.
fn child_references<'a>(message: &MessageText<'a>) -> Option<List<'a>> {
    if message.masthead().data_fields.signature_body().bytes() != b"a(so)" {
        return None;
    }
    match only_value(message)? {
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

impl Default for RequestObjectChild {
    fn default() -> Self {
        Self::new()
    }
}

impl RequestObjectChild {
    /// Prepares a query with no active connection.
    #[must_use]
    pub fn new() -> Self {
        Self(RequestIndividual::new())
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
    use infrastructure_dbus::{DirectoryPath, TypeUnique};

    use super::super::individual_query::test_suite::answer;
    use super::*;

    // The answer with these children of an application.
    fn children(paths: &[&str]) -> Vec<u8> {
        answer("a(so)", None, |body| {
            let mark = body.open_list(TypeUnique::new(b"(so)").unwrap()).unwrap();
            for path in paths {
                body.open_structure().unwrap();
                body.write_string(":1.7").unwrap();
                body.write_path(DirectoryPath::new(path.as_bytes()).unwrap())
                    .unwrap();
                body.close_structure();
            }
            body.close_list(mark).unwrap();
        })
    }

    // A child that does not exist takes the place of no other one, wherever it comes.
    #[test]
    fn a_null_child_leaves_its_place_to_the_others() {
        for (paths, lacks_place) in [
            (["/one", "/two", PATH_NULL], false),
            ([PATH_NULL, "/one", "/two"], false),
            (["/one", "/two", "/three"], true),
        ] {
            let bytes = children(&paths);
            let message = MessageText::decode_message(&bytes).unwrap();
            let mut places = [TextFixed::new(); 2];
            let copied = copy_children(&message, ":1.7", &mut places).unwrap();
            assert_eq!(
                places.map(|path| path.as_str().to_owned()),
                ["/one", "/two"]
            );
            assert_eq!(copied.lacks_place, lacks_place, "{paths:?}");
            assert!(!copied.is_whole());
        }
    }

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
