use application_layer::queries::{AskedLink, IndexLink, LinkQueries, QueryRefusal, Reply};
use std::fmt::Write as _;

use accessible_mirror::PATH_NULL;
use domain::{PositionCursor, ReferenceObject, TextFixed};
use infrastructure_dbus::MessageText;

use super::CAPACITY_REFERENCE;
use super::individual_query::{
    EndIndividual, MethodIndividual, NameStep, RequestIndividual, only_value,
};
use super::related_name::copy_name;
use crate::batch::{ArgumentsBatch, Query, reference};
use crate::generated::constants::{
    INTERFACE_ORG_A11Y_ATSPI_HYPERTEXT, METHOD_ORG_A11Y_ATSPI_HYPERTEXT_GET_LINK_INDEX,
};
use crate::generated::responses::read_response_org_a11y_atspi_hypertext_get_link_index;
use crate::service::ServiceMirror;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Index,
    Link,
    Anchor,
    /// What the object is, before its name is asked.
    Role,
    Name,
}

/// Reusable storage for the chain `GetLink`, `GetObject` and `Accessible.Name`.
pub struct RequestLink {
    individual: RequestIndividual,
    step: Step,
    bus: TextFixed<CAPACITY_REFERENCE>,
    file_path: TextFixed<CAPACITY_REFERENCE>,
    item_index: Option<IndexLink>,
    only_object: bool,
    /// The application answered, and its answer has no link.
    is_final: bool,
}

impl Default for RequestLink {
    fn default() -> Self {
        Self::new()
    }
}

impl RequestLink {
    #[must_use]
    pub fn new() -> Self {
        Self {
            individual: RequestIndividual::new(),
            step: Step::Link,
            bus: TextFixed::new(),
            file_path: TextFixed::new(),
            item_index: None,
            only_object: false,
            is_final: false,
        }
    }

    // The place of the link among those of its text.
    pub(super) const fn item_index(&self) -> Option<IndexLink> {
        self.item_index
    }

    // Prepares the query with the provider's identity.
    fn prepare(&mut self, sender: &str, step: Step, only_object: bool) {
        self.bus.clear();
        let _ = self.bus.write_str(sender);
        self.file_path.clear();
        self.item_index = None;
        self.step = step;
        self.only_object = only_object;
        self.is_final = false;
    }
}

impl AskedLink for RequestLink {
    fn is_final(&self) -> bool {
        self.is_final || self.individual.is_refused()
    }

    fn path_anchor(&self) -> &str {
        self.file_path.as_str()
    }
}

impl LinkQueries for ServiceMirror {
    type Question = RequestLink;

    fn start_link(
        &mut self,
        request: &mut RequestLink,
        origin_state: ReferenceObject<'_>,
        item_index: IndexLink,
    ) -> Result<(), QueryRefusal> {
        request.prepare(origin_state.sender, Step::Link, false);
        request.item_index = Some(item_index);
        self.start_individual(
            &mut request.individual,
            origin_state.sender,
            origin_state.file_path,
            Query::Link(item_index),
        )
    }

    fn start_link_object(
        &mut self,
        request: &mut RequestLink,
        origin_state: ReferenceObject<'_>,
        item_index: IndexLink,
    ) -> Result<(), QueryRefusal> {
        self.start_link(request, origin_state, item_index)?;
        request.only_object = true;
        Ok(())
    }

    fn is_link_public(&self, request: &RequestLink) -> bool {
        let source = ReferenceObject {
            sender: request.bus.as_str(),
            file_path: request.file_path.as_str(),
        };
        self.stayed_public(&request.individual, source)
    }

    fn advance_link<const N: usize>(
        &mut self,
        request: &mut RequestLink,
        object_name: &mut TextFixed<N>,
    ) -> Result<Reply, QueryRefusal> {
        match request.step {
            Step::Index => self.advance_link_index(request),
            Step::Role => self.advance_link_role(request),
            Step::Name => self.advance_link_name(request, object_name),
            Step::Link | Step::Anchor => self.advance_link_object(request),
        }
    }

    fn cancel_link(&mut self, request: &mut RequestLink) {
        self.cancel_individual(&mut request.individual);
    }
}

impl ServiceMirror {
    // Requests the index of the link occupying a character of the text.
    pub(super) fn start_link_object_at_offset(
        &mut self,
        request: &mut RequestLink,
        source: ReferenceObject<'_>,
        offset: PositionCursor,
    ) -> Result<bool, QueryRefusal> {
        let Ok(offset) = i32::try_from(offset.offset()) else {
            return Ok(false);
        };
        request.prepare(source.sender, Step::Index, true);
        let _ = request.file_path.write_str(source.file_path);
        if request.bus.trimmed() || request.file_path.trimmed() {
            return Ok(false);
        }
        self.send_individual(
            &mut request.individual,
            source,
            MethodIndividual {
                interface: INTERFACE_ORG_A11Y_ATSPI_HYPERTEXT,
                member: METHOD_ORG_A11Y_ATSPI_HYPERTEXT_GET_LINK_INDEX,
                call_arguments: ArgumentsBatch::Integer(offset),
            },
        )?;
        Ok(true)
    }

    // Ask for the name of the object that has just been found.
    pub(super) fn start_link_name(
        &mut self,
        request: &mut RequestLink,
    ) -> Result<(), QueryRefusal> {
        let source = ReferenceObject {
            sender: request.bus.as_str(),
            file_path: request.file_path.as_str(),
        };
        let step = self.start_public_name(&mut request.individual, source)?;
        // a private object ends the way, and it would end in the same way again
        request.is_final |= step == NameStep::Refused;
        request.step = if step == NameStep::Role {
            Step::Role
        } else {
            Step::Name
        };
        Ok(())
    }

    // Go on to the name once the object is known to be public.
    fn advance_link_role(&mut self, request: &mut RequestLink) -> Result<Reply, QueryRefusal> {
        let source = ReferenceObject {
            sender: request.bus.as_str(),
            file_path: request.file_path.as_str(),
        };
        Ok(
            match self.follow_public_name(&mut request.individual, source)? {
                EndIndividual::InProgress => Reply::Pending,
                EndIndividual::Response(NameStep::Name) => {
                    request.step = Step::Name;
                    Reply::Pending
                }
                EndIndividual::Response(_) => {
                    request.is_final = true;
                    Reply::Unavailable
                }
                EndIndividual::Unsuccessful => Reply::Unavailable,
            },
        )
    }

    // Collects the index and returns to the same object to request its link.
    fn advance_link_index(&mut self, request: &mut RequestLink) -> Result<Reply, QueryRefusal> {
        let end = self.advance_individual(&mut request.individual, link_index)?;
        let index = match end {
            EndIndividual::InProgress => return Ok(Reply::Pending),
            EndIndividual::Response(Some(index)) => index,
            _ => return Ok(Reply::Unavailable),
        };
        request.step = Step::Link;
        request.item_index = Some(index);
        self.start_individual(
            &mut request.individual,
            request.bus.as_str(),
            request.file_path.as_str(),
            Query::Link(index),
        )?;
        Ok(Reply::Pending)
    }

    // Collects the link path or the path of the object it points to.
    fn advance_link_object(&mut self, request: &mut RequestLink) -> Result<Reply, QueryRefusal> {
        let end_point = self.advance_individual(&mut request.individual, |correspondence| {
            read_path(correspondence, request.bus.as_str(), &mut request.file_path)
        })?;
        match end_point {
            EndIndividual::InProgress => return Ok(Reply::Pending),
            EndIndividual::Response(Some(true)) => {}
            EndIndividual::Response(Some(false)) => {
                request.is_final = true;
                return Ok(Reply::Unavailable);
            }
            // an answer that cannot be read does not say that there is no link
            EndIndividual::Response(None) | EndIndividual::Unsuccessful => {
                return Ok(Reply::Unavailable);
            }
        }
        if request.only_object && request.step == Step::Anchor {
            return Ok(Reply::Ready(()));
        }
        if request.step == Step::Link {
            request.step = Step::Anchor;
            let (bus, path) = (request.bus.as_str(), request.file_path.as_str());
            self.start_individual(&mut request.individual, bus, path, Query::FirstAnchor)?;
        } else {
            self.start_link_name(request)?;
        }
        Ok(Reply::Pending)
    }

    // Collects the accessible name of the anchor, the last step of the chain.
    fn advance_link_name<const N: usize>(
        &mut self,
        request: &mut RequestLink,
        object_name: &mut TextFixed<N>,
    ) -> Result<Reply, QueryRefusal> {
        let end = self.advance_individual(&mut request.individual, |correspondence| {
            copy_name(correspondence, object_name)
        })?;
        Ok(match end {
            EndIndividual::InProgress => Reply::Pending,
            EndIndividual::Response(_) if !self.is_link_public(request) => {
                request.is_final = true;
                Reply::Unavailable
            }
            EndIndividual::Response(true) => Reply::Ready(()),
            // a name that cannot be read may still come well
            EndIndividual::Response(false) | EndIndividual::Unsuccessful => Reply::Unavailable,
        })
    }
}

// Rejects negative indices and replies of another type.
fn link_index(message: &MessageText<'_>) -> Option<IndexLink> {
    if message.masthead().data_fields.signature_body().bytes() != b"i" {
        return None;
    }
    let mut body = message.message_body();
    let (index,) = read_response_org_a11y_atspi_hypertext_get_link_index(&mut body).ok()?;
    if body.remaining() != 0 {
        return None;
    }
    IndexLink::new(index)
}

// Copy the path of an object of the same application, and tell whether there was one.
pub(super) fn copy_path(
    correspondence: &MessageText<'_>,
    emitter: &str,
    destination: &mut TextFixed<CAPACITY_REFERENCE>,
) -> bool {
    read_path(correspondence, emitter, destination) == Some(true)
}

// Copy the path of an object, or tell that there is none. Nothing if the answer cannot be used.
pub(super) fn read_path(
    correspondence: &MessageText<'_>,
    emitter: &str,
    destination: &mut TextFixed<CAPACITY_REFERENCE>,
) -> Option<bool> {
    if correspondence
        .masthead()
        .data_fields
        .signature_body()
        .bytes()
        != b"(so)"
    {
        return None;
    }
    let (bus, file_path) = reference(only_value(correspondence)?)?;
    if file_path == PATH_NULL {
        return Some(false);
    }
    if bus != emitter || file_path.len() > CAPACITY_REFERENCE {
        return None;
    }
    destination.clear();
    let _ = destination.write_str(file_path);
    Some(true)
}
