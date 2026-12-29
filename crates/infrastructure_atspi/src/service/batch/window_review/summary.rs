//! Gather the structure of a loaded web document without reading its text.

use std::task::Poll;

use domain::{ObjectId, PageSummary, Role, WebContainer, object_current};

use super::discovery::{DiscoveryScope, DocumentDiscovery};
use crate::mirror::{Mirror, table::option_flags};
use crate::navigation_target::web_document;
use crate::service::ServiceMirror;

// Keeps the bounded traversal tied to its document and provider.
pub struct RequestPageSummary {
    document: ObjectId,
    sender: String,
    discovery: DocumentDiscovery,
}

impl ServiceMirror {
    // Prepare discovery for the loaded web document.
    #[must_use]
    pub fn request_page_summary(&mut self, document: ObjectId) -> Option<RequestPageSummary> {
        let view = self.mirror.accessible_object(document)?;
        if view.role != Role::DocumentWeb
            || view.defunct()
            || view.obsolete(option_flags::OBSOLETE_ROLE)
        {
            return None;
        }
        if !object_current(view.states) {
            self.mirror
                .invalidate_data(document, option_flags::OBSOLETE_STATES);
        }
        let (sender, file_path) = self.mirror.reference(document)?;
        Some(RequestPageSummary {
            document,
            sender: sender.to_owned(),
            discovery: DocumentDiscovery::new(file_path, DiscoveryScope::Document)?,
        })
    }

    // Count the discovered roles once metadata is ready or the deadline expires.
    pub fn advance_page_summary(&mut self, request: &mut RequestPageSummary) -> Poll<PageSummary> {
        if !request
            .discovery
            .advance(self, &request.sender, request.document)
        {
            return Poll::Pending;
        }
        Poll::Ready(count_page_roles(&self.mirror, request))
    }

    // Release any query left in flight when focus or the page changes.
    pub fn cancel_page_summary(&mut self, request: &mut RequestPageSummary) {
        request.discovery.cancel(self);
    }
}

// Count current objects in this document, excluding nested documents.
fn count_page_roles(mirror: &Mirror, request: &RequestPageSummary) -> PageSummary {
    let mut summary = PageSummary {
        partial: request.discovery.partial,
        ..PageSummary::default()
    };
    let objects = request
        .discovery
        .paths()
        .filter_map(|path| mirror.id_of(&request.sender, path));
    for object in objects.filter(|&object| web_document(mirror, object) == Some(request.document)) {
        let Some(view) = mirror.accessible_object(object).filter(|view| {
            !view.obsolete(option_flags::OBSOLETE_ROLE | option_flags::OBSOLETE_STATES)
                && object_current(view.states)
        }) else {
            continue;
        };
        match view.role {
            Role::Title => summary.headings += 1,
            Role::Link => summary.links += 1,
            role => {
                let xml_roles = (!view.obsolete(option_flags::OBSOLETE_ATTRIBUTES))
                    .then(|| mirror.attributes(object))
                    .flatten()
                    .and_then(|attributes| attributes.retrieve_value("xml-roles"));
                match WebContainer::from_role(role, xml_roles) {
                    Some(WebContainer::Landmark(_)) => summary.landmarks += 1,
                    Some(WebContainer::Form) => summary.forms += 1,
                    Some(WebContainer::Table) => summary.tables += 1,
                    _ => {}
                }
            }
        }
    }
    summary
}
