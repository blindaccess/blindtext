//! Asynchronous and bounded query of a link's target.

use domain::{ObjectId, TextFixed};
use infrastructure_dbus::{Amount, MessageText};

use crate::batch::Query;
use crate::service::{ErrorService, ServiceMirror};

use super::individual_query::{EndIndividual, MethodIndividual, RequestIndividual, only_value};
use super::related_name::RelatedNameState;
use crate::batch::ArgumentsBatch;
use crate::generated::constants::{
    INTERFACE_ORG_A11Y_ATSPI_DOCUMENT, METHOD_ORG_A11Y_ATSPI_DOCUMENT_GET_ATTRIBUTE_VALUE,
};
use crate::input_event::ReferenceObject;

/// Reusable storage for an individual target request.
pub struct RequestUri(RequestIndividual);

impl Default for RequestUri {
    fn default() -> Self {
        Self::new()
    }
}

impl RequestUri {
    /// Creates an empty request.
    #[must_use]
    pub fn new() -> Self {
        Self(RequestIndividual::new())
    }

    /// Indicates whether a request is in flight.
    #[must_use]
    pub const fn active_state(&self) -> bool {
        self.0.active_state()
    }
}

impl ServiceMirror {
    /// Request the current web document address asynchronously.
    #[must_use]
    pub fn start_document_uri(&mut self, request: &mut RequestUri, document: ObjectId) -> bool {
        let Some((sender, path)) = self.mirror().reference(document) else {
            return false;
        };
        let chromium = self
            .label_of(sender)
            .and_then(|label| label.toolkit())
            .is_some_and(|toolkit| toolkit.eq_ignore_ascii_case("chromium"));
        let attribute = if chromium { "URI" } else { "DocURL" };
        let (sender, path) = (sender.to_owned(), path.to_owned());
        self.send_individual(
            &mut request.0,
            ReferenceObject {
                sender: &sender,
                file_path: &path,
            },
            MethodIndividual {
                interface: INTERFACE_ORG_A11Y_ATSPI_DOCUMENT,
                member: METHOD_ORG_A11Y_ATSPI_DOCUMENT_GET_ATTRIBUTE_VALUE,
                call_arguments: ArgumentsBatch::AText(attribute),
            },
        )
        .is_ok()
    }

    /// Requests `Hyperlink.GetURI(0)` from the link object, without waiting for the reply. A
    /// previous request in the same storage is cancelled first.
    ///
    /// # Errors
    /// The application is not registered or the request could not be sent.
    pub fn start_uri(
        &mut self,
        request: &mut RequestUri,
        bus: &str,
        file_path: &str,
    ) -> Result<(), ErrorService> {
        self.start_individual(&mut request.0, bus, file_path, Query::Uri)
    }

    /// Collects the target without blocking; the buffer truncates at character boundaries.
    ///
    /// # Errors
    /// The connection loop was closed.
    pub fn advance_uri<const N: usize>(
        &mut self,
        request: &mut RequestUri,
        destination: &mut TextFixed<N>,
    ) -> Result<RelatedNameState, ErrorService> {
        let end_point = self.advance_individual(&mut request.0, |correspondence| {
            copy_uri(correspondence, destination)
        })?;
        Ok(match end_point {
            EndIndividual::InProgress => RelatedNameState::InProgress,
            EndIndividual::Response(true) => RelatedNameState::Completed,
            EndIndividual::Response(false) | EndIndividual::Unsuccessful => {
                RelatedNameState::Unsuccessful
            }
        })
    }

    /// Cancels the request and discards its later replies.
    pub fn cancel_uri(&mut self, request: &mut RequestUri) {
        self.cancel_individual(&mut request.0);
    }
}

fn copy_uri<const N: usize>(
    correspondence: &MessageText<'_>,
    destination: &mut TextFixed<N>,
) -> bool {
    let Some(Amount::StringValue(uri)) = only_value(correspondence) else {
        return false;
    };
    let Ok(uri) = uri.spoken_text() else {
        return false;
    };
    destination.clear();
    let _ = std::fmt::Write::write_str(destination, uri.trim_start());
    true
}
