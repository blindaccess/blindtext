//! Asynchronous query of an object's attributes.

use accessible_mirror::option_flags;
use application_layer::queries::{AttributeQueries, QueryRefusal, Reply};
use domain::{ObjectId, ReferenceObject};
use infrastructure_dbus::{Amount, MessageText};

use crate::batch::Query;
use crate::responses::pack_attributes;
use crate::service::ServiceMirror;

use super::individual_query::{EndIndividual, RequestIndividual, only_value};

/// Reusable storage of the request to the provider.
pub struct RequestObjectAttributes(RequestIndividual);

impl Default for RequestObjectAttributes {
    fn default() -> Self {
        Self::new()
    }
}

impl RequestObjectAttributes {
    /// Prepares an empty query.
    #[must_use]
    pub fn new() -> Self {
        Self(RequestIndividual::new())
    }
}

// Accepts the string dictionary of Accessible.GetAttributes.
fn read_attributes(response: &MessageText<'_>, draft: &mut Vec<u8>) -> bool {
    let signature = response.masthead().data_fields.signature_body();
    if signature.bytes() != Query::Attributes.answer_signature() {
        return false;
    }
    let Some(Amount::Dictionary(entries)) = only_value(response) else {
        return false;
    };
    pack_attributes(&entries, draft).is_ok()
}
impl AttributeQueries for ServiceMirror {
    type Question = RequestObjectAttributes;

    fn doubt_attributes(&mut self, object: ObjectId) {
        self.mirror
            .invalidate_data(object, option_flags::OBSOLETE_ATTRIBUTES);
    }

    fn doubt_states(&mut self, object: ObjectId) {
        self.mirror
            .invalidate_data(object, option_flags::OBSOLETE_STATES);
    }

    fn start_object_attributes(
        &mut self,
        request: &mut RequestObjectAttributes,
        source: ReferenceObject<'_>,
    ) -> Result<(), QueryRefusal> {
        self.start_patient_individual(&mut request.0, source, Query::Attributes)
    }

    fn advance_object_attributes(
        &mut self,
        request: &mut RequestObjectAttributes,
        source: ReferenceObject<'_>,
    ) -> Result<Reply, QueryRefusal> {
        let mut draft = std::mem::take(&mut self.draft);
        let response = self.advance_individual(&mut request.0, |response| {
            read_attributes(response, &mut draft)
        });
        self.draft = draft;
        Ok(match response? {
            EndIndividual::InProgress => Reply::Pending,
            EndIndividual::Response(true) => {
                let editor = self.mirror.edit(source.sender, source.file_path)?;
                editor
                    .of_question(request.0.question)
                    .attributes(&self.draft);
                Reply::Ready(())
            }
            EndIndividual::Response(false) | EndIndividual::Unsuccessful => Reply::Unavailable,
        })
    }

    fn cancel_object_attributes(&mut self, request: &mut RequestObjectAttributes) {
        self.cancel_individual(&mut request.0);
    }
}
