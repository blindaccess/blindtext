//! Gather the structure of a loaded web document without reading its text.

use application_layer::queries::PageSummaryQueries;
use std::task::Poll;

use accessible_mirror::{Mirror, navigation_target::web_document, option_flags};
use domain::{ObjectId, PageSummary, Role, WebContainer, object_current};

use super::discovery::{DiscoveryScope, DocumentDiscovery};
use crate::service::ServiceMirror;

// Keeps the bounded traversal tied to its document and provider.
pub struct RequestPageSummary {
    document: ObjectId,
    sender: String,
    discovery: DocumentDiscovery,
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
        let Some(view) = mirror
            .accessible_object(object)
            .filter(|view| !view.defunct())
        else {
            continue;
        };
        if view.obsolete(option_flags::OBSOLETE_ROLE | option_flags::OBSOLETE_STATES) {
            // it changed after the visit, and may be one more of any kind
            summary.partial = true;
            continue;
        }
        if !object_current(view.states) {
            continue;
        }
        match view.role {
            Role::Title => summary.headings += 1,
            Role::Link => summary.links += 1,
            role => {
                let is_old = view.obsolete(option_flags::OBSOLETE_ATTRIBUTES);
                // it may be a form or a landmark, and nobody has told yet
                summary.partial |= is_old && WebContainer::depends_on_attributes(role);
                let xml_roles = (!is_old)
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
impl PageSummaryQueries for ServiceMirror {
    type Question = RequestPageSummary;

    fn request_page_summary(&mut self, document: ObjectId) -> Option<RequestPageSummary> {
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
        let (sender, path) = self.mirror.reference(document)?;
        Some(RequestPageSummary {
            document,
            sender: sender.to_owned(),
            discovery: DocumentDiscovery::new(path, DiscoveryScope::Document)?,
        })
    }

    fn advance_page_summary(&mut self, request: &mut RequestPageSummary) -> Poll<PageSummary> {
        if !request
            .discovery
            .advance(self, &request.sender, request.document)
        {
            return Poll::Pending;
        }
        Poll::Ready(count_page_roles(&self.mirror, request))
    }

    fn cancel_page_summary(&mut self, request: &mut RequestPageSummary) {
        request.discovery.cancel(self);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use accessible_mirror::test_objects::{declare_old, web_page};

    use super::*;

    // A link that changed after its visit may still be one, so the count says that it is not whole.
    #[test]
    fn a_link_that_changed_leaves_the_count_unfinished() {
        const SENDER: &str = ":1.7";
        for has_changed in [false, true] {
            let mut mirror = web_page(SENDER, "/page", &["/one", "/two"]);
            for path in ["/one", "/two"] {
                let mut link = mirror.edit(SENDER, path).unwrap();
                link.role(Role::Link.number());
            }
            let mut discovery = DocumentDiscovery::new("/page", DiscoveryScope::Document).unwrap();
            for path in ["/one", "/two"] {
                discovery.note_seen(path);
            }
            if has_changed {
                declare_old(&mut mirror, SENDER, "/one", "accessible-role");
            }
            let request = RequestPageSummary {
                document: mirror.id_of(SENDER, "/page").unwrap(),
                sender: SENDER.to_owned(),
                discovery,
            };
            let summary = count_page_roles(&mirror, &request);
            let expected = if has_changed { (1, true) } else { (2, false) };
            assert_eq!((summary.links, summary.partial), expected);
        }
    }
}
