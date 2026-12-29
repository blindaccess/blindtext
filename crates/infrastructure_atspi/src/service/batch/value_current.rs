//! Cancellable asynchronous query of Value.CurrentValue.

use infrastructure_dbus::MessageText;

use super::individual_query::{EndIndividual, RequestIndividual};
use crate::batch::Query;
use crate::generated::properties::read_property_org_a11y_atspi_value_current_value;
use crate::input_event::ReferenceObject;
use crate::service::{ErrorService, ServiceMirror};

/// Result of the current-value query.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StateValueCurrent {
    InProgress,
    Amount(f64),
    Unsuccessful,
}

/// Reusable storage for a current-value query.
pub struct RequestValueCurrent(RequestIndividual);

impl Default for RequestValueCurrent {
    fn default() -> Self {
        Self::new()
    }
}

impl RequestValueCurrent {
    /// Creates an empty request.
    #[must_use]
    pub fn new() -> Self {
        Self(RequestIndividual::new())
    }
}

impl ServiceMirror {
    /// Starts the query without waiting; cancels any previous request in this storage.
    ///
    /// # Errors
    /// The application is not registered or the request could not be sent.
    pub fn start_value_current(
        &mut self,
        request: &mut RequestValueCurrent,
        accessible_object: ReferenceObject<'_>,
    ) -> Result<(), ErrorService> {
        self.start_individual(
            &mut request.0,
            accessible_object.sender,
            accessible_object.file_path,
            Query::ValueCurrent,
        )
    }

    /// Collects the reply without blocking and rejects non-finite values.
    ///
    /// # Errors
    /// The connection loop was closed.
    pub fn advance_value_current(
        &mut self,
        request: &mut RequestValueCurrent,
    ) -> Result<StateValueCurrent, ErrorService> {
        Ok(
            match self.advance_individual(&mut request.0, fetch_value)? {
                EndIndividual::InProgress => StateValueCurrent::InProgress,
                EndIndividual::Response(Some(input_value)) => {
                    StateValueCurrent::Amount(input_value)
                }
                EndIndividual::Response(None) | EndIndividual::Unsuccessful => {
                    StateValueCurrent::Unsuccessful
                }
            },
        )
    }

    /// Cancels the request and discards its later replies.
    pub fn cancel_value_current(&mut self, request: &mut RequestValueCurrent) {
        self.cancel_individual(&mut request.0);
    }
}

pub(super) fn fetch_value(correspondence: &MessageText<'_>) -> Option<f64> {
    if correspondence
        .masthead()
        .data_fields
        .signature_body()
        .bytes()
        != b"v"
    {
        return None;
    }
    let input_value =
        read_property_org_a11y_atspi_value_current_value(&mut correspondence.message_body())
            .ok()??;
    input_value.is_finite().then_some(input_value)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::*;
    use infrastructure_dbus::{
        DataFields, Flags, MethodSignature, OrderBytes, TypeMessage, TypeUnique, WriterMessage,
    };

    fn response(
        value_type: &[u8],
        author: impl FnOnce(&mut infrastructure_dbus::Writer<'_>),
    ) -> Vec<u8> {
        let mut bytes = vec![0; 256];
        let data_fields = DataFields {
            serial_response: Some(1),
            signature: Some(MethodSignature::new(b"v").unwrap()),
            ..DataFields::default()
        };
        let mut correspondence = WriterMessage::new(
            &mut bytes,
            OrderBytes::Small,
            (TypeMessage::ReturnMethod, Flags::default()),
            1,
            &data_fields,
        )
        .unwrap();
        correspondence
            .message_body()
            .open_variant(TypeUnique::new(value_type).unwrap())
            .unwrap();
        author(correspondence.message_body());
        correspondence.message_body().close_variant();
        correspondence.complete().unwrap().to_vec()
    }

    #[test]
    fn accepts_only_finite_f64() {
        for input_value in [0.0, -3.5, f64::INFINITY, f64::NAN] {
            let bytes = response(b"d", |e| e.write_double(input_value).unwrap());
            let correspondence = MessageText::decode_message(&bytes).unwrap();
            assert_eq!(
                fetch_value(&correspondence),
                input_value.is_finite().then_some(input_value)
            );
        }
        let bytes = response(b"i", |e| e.write_i32(0).unwrap());
        assert_eq!(
            fetch_value(&MessageText::decode_message(&bytes).unwrap()),
            None
        );
    }
}
