//! Asynchronous query of an object's attributes.

use domain::ObjectId;
use infrastructure_dbus::{Amount, MessageText};

use crate::batch::Query;
use crate::input_event::ReferenceObject;
use crate::mirror::table::option_flags;
use crate::responses::pack_attributes;
use crate::service::{ErrorService, ServiceMirror};

use super::individual_query::{EndIndividual, RequestIndividual, only_value};

/// State of the attributes query.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ObjectAttributesReply {
    Pending,
    Stored,
    Unavailable,
}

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

impl ServiceMirror {
    /// Takes the attributes of an object for old ones, so whoever needs them asks again.
    pub fn doubt_attributes(&mut self, object: ObjectId) {
        self.mirror
            .invalidate_data(object, option_flags::OBSOLETE_ATTRIBUTES);
    }

    /// Takes the states of an object for old ones, so its next batch asks for them.
    pub fn doubt_states(&mut self, object: ObjectId) {
        self.mirror
            .invalidate_data(object, option_flags::OBSOLETE_STATES);
    }

    /// Asks for the attributes without waiting for the answer. A page that has just changed answers late,
    /// and what it inserted is lost without them.
    ///
    /// # Errors
    /// The application is not available or the request could not be issued.
    pub fn start_object_attributes(
        &mut self,
        request: &mut RequestObjectAttributes,
        source: ReferenceObject<'_>,
    ) -> Result<(), ErrorService> {
        self.start_patient_individual(&mut request.0, source, Query::Attributes)
    }

    /// Collects the attributes and stores them in the mirror.
    ///
    /// # Errors
    /// The query's connection was closed.
    pub fn advance_object_attributes(
        &mut self,
        request: &mut RequestObjectAttributes,
        source: ReferenceObject<'_>,
    ) -> Result<ObjectAttributesReply, ErrorService> {
        let mut draft = std::mem::take(&mut self.draft);
        let response = self.advance_individual(&mut request.0, |response| {
            read_attributes(response, &mut draft)
        });
        self.draft = draft;
        Ok(match response? {
            EndIndividual::InProgress => ObjectAttributesReply::Pending,
            EndIndividual::Response(true) => {
                let editor = self.mirror.edit(source.sender, source.file_path)?;
                editor
                    .of_question(request.0.question)
                    .attributes(&self.draft);
                ObjectAttributesReply::Stored
            }
            EndIndividual::Response(false) | EndIndividual::Unsuccessful => {
                ObjectAttributesReply::Unavailable
            }
        })
    }

    /// Cancels the query when the document stops being active.
    pub fn cancel_object_attributes(&mut self, request: &mut RequestObjectAttributes) {
        self.cancel_individual(&mut request.0);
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
