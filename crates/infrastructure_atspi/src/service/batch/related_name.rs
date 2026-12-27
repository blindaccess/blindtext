//! Asynchronous and bounded query of a relation target's name.

use domain::TextFixed;
use infrastructure_dbus::{Amount, MessageText};

use crate::batch::Query;
use crate::responses::text_of_the_variant;
use crate::service::{ErrorService, ServiceMirror};

use super::individual_query::{EndIndividual, RequestIndividual};

/// State of a related-name request.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RelatedNameState {
    InProgress,
    Completed,
    Unsuccessful,
}

/// Reusable storage of an individual name request.
pub struct RequestNameRelated(RequestIndividual);

impl RequestNameRelated {
    /// Creates an empty request.
    #[must_use]
    pub fn new_item() -> Self {
        Self(RequestIndividual::new_item())
    }

    /// Indicates whether a request is in flight.
    #[must_use]
    pub const fn active_state(&self) -> bool {
        self.0.active_state()
    }
}

impl ServiceMirror {
    /// Requests Accessible.Name via Properties.Get, without waiting for the reply. A previous
    /// request in the same storage is cancelled first.
    ///
    /// # Errors
    /// The application is not registered or the request could not be sent.
    pub fn start_name_related(
        &mut self,
        request: &mut RequestNameRelated,
        bus: &str,
        file_path: &str,
    ) -> Result<(), ErrorService> {
        self.start_individual(&mut request.0, bus, file_path, Query::TokenName)
    }

    /// Collects the name without blocking; the buffer truncates at character boundaries.
    ///
    /// # Errors
    /// The connection loop was closed.
    pub fn advance_name_related<const N: usize>(
        &mut self,
        request: &mut RequestNameRelated,
        destination: &mut TextFixed<N>,
    ) -> Result<RelatedNameState, ErrorService> {
        let end_point = self.advance_individual(&mut request.0, |correspondence| {
            copy_name(correspondence, destination)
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
    pub fn cancel_name_related(&mut self, request: &mut RequestNameRelated) {
        self.cancel_individual(&mut request.0);
    }
}

pub(super) fn copy_name<const N: usize>(
    correspondence: &MessageText<'_>,
    destination: &mut TextFixed<N>,
) -> bool {
    let Some(Ok(Amount::Alternative(variant))) = correspondence.input_values().next() else {
        return false;
    };
    let Ok(object_name) = text_of_the_variant(variant) else {
        return false;
    };
    destination.clear();
    let _ = std::fmt::Write::write_str(destination, object_name);
    true
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::*;
    use infrastructure_dbus::{
        DataFields, Flags, MethodSignature, OrderBytes, TypeMessage, TypeUnique, WriterMessage,
    };

    fn response(
        signature_internal: &str,
        author: impl FnOnce(&mut infrastructure_dbus::Writer<'_>),
    ) -> Vec<u8> {
        let mut bytes = vec![0; 512];
        let data_fields = DataFields {
            serial_response: Some(1),
            signature: Some(MethodSignature::new_instance(b"v").unwrap()),
            ..DataFields::default()
        };
        let mut correspondence = WriterMessage::new_item(
            &mut bytes,
            OrderBytes::Small,
            TypeMessage::ReturnMethod,
            Flags::default(),
            1,
            &data_fields,
        )
        .unwrap();
        let message_body = correspondence.message_body();
        message_body
            .open_variant(TypeUnique::new_item(signature_internal.as_bytes()).unwrap())
            .unwrap();
        author(message_body);
        message_body.close_variant();
        correspondence.complete().unwrap().to_vec()
    }

    #[test]
    fn copies_name_and_rejects_other_property() {
        let bytes = response("s", |e| e.write_string("árbol").unwrap());
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        let mut destination = TextFixed::<4>::new_item();
        assert!(copy_name(&correspondence, &mut destination));
        assert_eq!(destination.as_str(), "árb");
        let bytes = response("u", |e| e.write_u32(3).unwrap());
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        assert!(!copy_name(&correspondence, &mut destination));
        assert_eq!(destination.as_str(), "árb");
    }
}
