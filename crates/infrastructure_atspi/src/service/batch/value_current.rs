//! Cancellable asynchronous query of Value.CurrentValue.

use application_layer::queries::{QueryRefusal, Reply, ValueQueries};
use domain::ReferenceObject;
use infrastructure_dbus::MessageText;

use super::individual_query::{EndIndividual, RequestIndividual};
use crate::batch::Query;
use crate::generated::properties::read_property_org_a11y_atspi_value_current_value;
use crate::service::ServiceMirror;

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
    let mut body = correspondence.message_body();
    let value = read_property_org_a11y_atspi_value_current_value(&mut body).ok()??;
    (body.remaining() == 0 && value.is_finite()).then_some(value)
}

impl ValueQueries for ServiceMirror {
    type Question = RequestValueCurrent;

    fn start_value_current(
        &mut self,
        request: &mut RequestValueCurrent,
        accessible_object: ReferenceObject<'_>,
    ) -> Result<(), QueryRefusal> {
        self.start_individual(
            &mut request.0,
            accessible_object.sender,
            accessible_object.path,
            Query::ValueCurrent,
        )
    }

    fn advance_value_current(
        &mut self,
        request: &mut RequestValueCurrent,
    ) -> Result<Reply<f64>, QueryRefusal> {
        Ok(
            match self.advance_individual(&mut request.0, fetch_value)? {
                EndIndividual::InProgress => Reply::Pending,
                EndIndividual::Response(Some(value)) => Reply::Ready(value),
                EndIndividual::Response(None) | EndIndividual::Unsuccessful => Reply::Unavailable,
            },
        )
    }

    fn cancel_value_current(&mut self, request: &mut RequestValueCurrent) {
        self.cancel_individual(&mut request.0);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::super::individual_query::test_suite::answer;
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
        for number in [0.0, -3.5, f64::INFINITY, f64::NAN] {
            let bytes = response(b"d", |e| e.write_double(number).unwrap());
            let correspondence = MessageText::decode_message(&bytes).unwrap();
            assert_eq!(
                fetch_value(&correspondence),
                number.is_finite().then_some(number)
            );
        }
        // a number with something after it that its signature does not tell is not an answer
        for (is_followed, expected) in [(true, None), (false, Some(0.5))] {
            let bytes = answer("v", None, |body| {
                body.open_variant(TypeUnique::new(b"d").unwrap()).unwrap();
                body.write_double(0.5).unwrap();
                body.close_variant();
                if is_followed {
                    body.write_i32(1).unwrap();
                }
            });
            let message = MessageText::decode_message(&bytes).unwrap();
            assert_eq!(fetch_value(&message), expected);
        }
        let bytes = response(b"i", |e| e.write_i32(0).unwrap());
        assert_eq!(
            fetch_value(&MessageText::decode_message(&bytes).unwrap()),
            None
        );
    }
}
