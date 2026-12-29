use std::fmt::Write as _;

use domain::{PositionCursor, TextFixed};
use infrastructure_dbus::MessageText;

use super::CAPACITY_REFERENCE;
use super::individual_query::{EndIndividual, MethodIndividual, NameStep, RequestIndividual};
use super::related_name::copy_name;
use crate::batch::{ArgumentsBatch, IndexLink, Query, reference};
use crate::generated::constants::{
    INTERFACE_ORG_A11Y_ATSPI_HYPERTEXT, METHOD_ORG_A11Y_ATSPI_HYPERTEXT_GET_LINK_INDEX,
};
use crate::generated::responses::read_response_org_a11y_atspi_hypertext_get_link_index;
use crate::input_event::ReferenceObject;
use crate::mirror::PATH_NULL;
use crate::service::{ErrorService, ServiceMirror};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Index,
    Link,
    Anchor,
    /// What the object is, before its name is asked.
    Role,
    Name,
}

/// Non-blocking result of resolving a link selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateLink {
    InProgress,
    Completed,
    Unsuccessful,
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

impl RequestLink {
    #[must_use]
    pub fn new_item() -> Self {
        Self {
            individual: RequestIndividual::new_item(),
            step: Step::Link,
            bus: TextFixed::new_item(),
            file_path: TextFixed::new_item(),
            item_index: None,
            only_object: false,
            is_final: false,
        }
    }

    /// Whether an unsuccessful request would end in the same way if it were repeated. One without an
    /// answer in its time may still have it.
    #[must_use]
    pub const fn is_final(&self) -> bool {
        self.is_final || self.individual.is_refused()
    }

    /// Anchor path of a finished request.
    #[must_use]
    pub fn path_anchor(&self) -> &str {
        self.file_path.as_str()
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

impl ServiceMirror {
    /// Requests the link in the hypertext, replacing the previous request.
    ///
    /// # Errors
    /// The emitter is not registered or the query could not be sent.
    pub fn start_link(
        &mut self,
        request: &mut RequestLink,
        origin_state: ReferenceObject<'_>,
        item_index: IndexLink,
    ) -> Result<(), ErrorService> {
        request.prepare(origin_state.sender, Step::Link, false);
        request.item_index = Some(item_index);
        self.start_individual(
            &mut request.individual,
            origin_state.sender,
            origin_state.file_path,
            Query::Link(item_index),
        )
    }

    /// Requests only the link's object: it finishes with its path in [`RequestLink::path_anchor`].
    ///
    /// # Errors
    /// The emitter is not registered or the query could not be sent.
    pub fn start_link_object(
        &mut self,
        request: &mut RequestLink,
        origin_state: ReferenceObject<'_>,
        item_index: IndexLink,
    ) -> Result<(), ErrorService> {
        self.start_link(request, origin_state, item_index)?;
        request.only_object = true;
        Ok(())
    }

    // Requests the index of the link occupying a character of the text.
    pub(super) fn start_link_object_at_offset(
        &mut self,
        request: &mut RequestLink,
        source: ReferenceObject<'_>,
        offset: PositionCursor,
    ) -> Result<bool, ErrorService> {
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
    ) -> Result<(), ErrorService> {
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

    /// Whether the object of a finished request is still public, and its name can be said.
    #[must_use]
    pub fn is_link_public(&self, request: &RequestLink) -> bool {
        let source = ReferenceObject {
            sender: request.bus.as_str(),
            file_path: request.file_path.as_str(),
        };
        self.stayed_public(&request.individual, source)
    }

    // Go on to the name once the object is known to be public.
    fn advance_link_role(&mut self, request: &mut RequestLink) -> Result<StateLink, ErrorService> {
        let source = ReferenceObject {
            sender: request.bus.as_str(),
            file_path: request.file_path.as_str(),
        };
        Ok(
            match self.follow_public_name(&mut request.individual, source)? {
                EndIndividual::InProgress => StateLink::InProgress,
                EndIndividual::Response(NameStep::Name) => {
                    request.step = Step::Name;
                    StateLink::InProgress
                }
                EndIndividual::Response(_) => {
                    request.is_final = true;
                    StateLink::Unsuccessful
                }
                EndIndividual::Unsuccessful => StateLink::Unsuccessful,
            },
        )
    }

    /// Advances one step. Only queries references returned by the source application.
    ///
    /// # Errors
    /// The connection failed while sending or collecting a query.
    pub fn advance_link<const N: usize>(
        &mut self,
        request: &mut RequestLink,
        object_name: &mut TextFixed<N>,
    ) -> Result<StateLink, ErrorService> {
        match request.step {
            Step::Index => self.advance_link_index(request),
            Step::Role => self.advance_link_role(request),
            Step::Name => self.advance_link_name(request, object_name),
            Step::Link | Step::Anchor => self.advance_link_object(request),
        }
    }

    // Collects the index and returns to the same object to request its link.
    fn advance_link_index(&mut self, request: &mut RequestLink) -> Result<StateLink, ErrorService> {
        let end = self.advance_individual(&mut request.individual, link_index)?;
        let index = match end {
            EndIndividual::InProgress => return Ok(StateLink::InProgress),
            EndIndividual::Response(Some(index)) => index,
            _ => return Ok(StateLink::Unsuccessful),
        };
        request.step = Step::Link;
        request.item_index = Some(index);
        self.start_individual(
            &mut request.individual,
            request.bus.as_str(),
            request.file_path.as_str(),
            Query::Link(index),
        )?;
        Ok(StateLink::InProgress)
    }

    // Collects the link path or the path of the object it points to.
    fn advance_link_object(
        &mut self,
        request: &mut RequestLink,
    ) -> Result<StateLink, ErrorService> {
        let end_point = self.advance_individual(&mut request.individual, |correspondence| {
            read_path(correspondence, request.bus.as_str(), &mut request.file_path)
        })?;
        match end_point {
            EndIndividual::InProgress => return Ok(StateLink::InProgress),
            EndIndividual::Response(Some(true)) => {}
            EndIndividual::Response(Some(false)) => {
                request.is_final = true;
                return Ok(StateLink::Unsuccessful);
            }
            // an answer that cannot be read does not say that there is no link
            EndIndividual::Response(None) | EndIndividual::Unsuccessful => {
                return Ok(StateLink::Unsuccessful);
            }
        }
        if request.only_object && request.step == Step::Anchor {
            return Ok(StateLink::Completed);
        }
        if request.step == Step::Link {
            request.step = Step::Anchor;
            let (bus, path) = (request.bus.as_str(), request.file_path.as_str());
            self.start_individual(&mut request.individual, bus, path, Query::FirstAnchor)?;
        } else {
            self.start_link_name(request)?;
        }
        Ok(StateLink::InProgress)
    }

    // Collects the accessible name of the anchor, the last step of the chain.
    fn advance_link_name<const N: usize>(
        &mut self,
        request: &mut RequestLink,
        object_name: &mut TextFixed<N>,
    ) -> Result<StateLink, ErrorService> {
        let end = self.advance_individual(&mut request.individual, |correspondence| {
            correspondence
                .masthead()
                .data_fields
                .signature_body()
                .bytes()
                == b"v"
                && copy_name(correspondence, object_name)
        })?;
        Ok(match end {
            EndIndividual::InProgress => StateLink::InProgress,
            EndIndividual::Response(true) if self.is_link_public(request) => StateLink::Completed,
            EndIndividual::Response(_) => {
                request.is_final = true;
                StateLink::Unsuccessful
            }
            EndIndividual::Unsuccessful => StateLink::Unsuccessful,
        })
    }

    /// Frees the request and discards its late replies.
    pub fn cancel_link(&mut self, request: &mut RequestLink) {
        self.cancel_individual(&mut request.individual);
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
    IndexLink::new_item(index)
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
    let (bus, file_path) = reference(correspondence.input_values().next()?.ok()?)?;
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
