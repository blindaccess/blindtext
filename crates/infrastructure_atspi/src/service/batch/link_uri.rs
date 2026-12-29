//! Asynchronous and bounded query of a link's target.

use application_layer::queries::{AddressQueries, AskedAddress, QueryRefusal, Reply};
use domain::{ObjectId, ReferenceObject, TextFixed};
use infrastructure_dbus::{Amount, MessageText};

use crate::batch::Query;
use crate::service::ServiceMirror;

use super::individual_query::{EndIndividual, MethodIndividual, RequestIndividual, only_value};
use crate::batch::ArgumentsBatch;
use crate::generated::constants::{
    INTERFACE_ORG_A11Y_ATSPI_DOCUMENT, METHOD_ORG_A11Y_ATSPI_DOCUMENT_GET_ATTRIBUTE_VALUE,
};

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
impl AskedAddress for RequestUri {
    fn active_state(&self) -> bool {
        self.0.active_state()
    }
}

impl AddressQueries for ServiceMirror {
    type Question = RequestUri;

    fn start_document_uri(&mut self, request: &mut RequestUri, document: ObjectId) -> bool {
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

    fn start_uri(
        &mut self,
        request: &mut RequestUri,
        bus: &str,
        file_path: &str,
    ) -> Result<(), QueryRefusal> {
        self.start_individual(&mut request.0, bus, file_path, Query::Uri)
    }

    fn advance_uri<const N: usize>(
        &mut self,
        request: &mut RequestUri,
        destination: &mut TextFixed<N>,
    ) -> Result<Reply, QueryRefusal> {
        let end_point = self.advance_individual(&mut request.0, |correspondence| {
            copy_uri(correspondence, destination)
        })?;
        Ok(match end_point {
            EndIndividual::InProgress => Reply::Pending,
            EndIndividual::Response(true) => Reply::Ready(()),
            EndIndividual::Response(false) | EndIndividual::Unsuccessful => Reply::Unavailable,
        })
    }

    fn cancel_uri(&mut self, request: &mut RequestUri) {
        self.cancel_individual(&mut request.0);
    }
}
