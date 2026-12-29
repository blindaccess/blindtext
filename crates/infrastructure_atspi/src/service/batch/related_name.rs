//! Asynchronous and bounded query of a relation target's name.

use domain::TextFixed;
use infrastructure_dbus::{Amount, MessageText};

use crate::input_event::ReferenceObject;
use crate::responses::text_of_the_variant;
use crate::service::{ErrorService, ServiceMirror};

use super::CAPACITY_REFERENCE;
use super::individual_query::{EndIndividual, NameStep, RequestIndividual, only_value};

/// State of a related-name request.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RelatedNameState {
    InProgress,
    Completed,
    Unsuccessful,
}

/// Reusable storage of an individual name request.
pub struct RequestNameRelated {
    request: RequestIndividual,
    /// The application and the object.
    place: Box<[TextFixed<CAPACITY_REFERENCE>; 2]>,
    step: NameStep,
}

impl Default for RequestNameRelated {
    fn default() -> Self {
        Self::new()
    }
}

impl RequestNameRelated {
    /// Creates an empty request.
    #[must_use]
    pub fn new() -> Self {
        Self {
            request: RequestIndividual::new(),
            place: Box::new([TextFixed::new(); 2]),
            step: NameStep::Refused,
        }
    }

    /// Indicates whether a request is in flight.
    #[must_use]
    pub const fn active_state(&self) -> bool {
        self.request.active_state()
    }

    // Keep whose name it is.
    fn address(&mut self, bus: &str, file_path: &str) {
        for (kept, text) in self.place.iter_mut().zip([bus, file_path]) {
            kept.clear();
            let _ = std::fmt::Write::write_str(kept, text);
        }
    }

    fn source(&self) -> ReferenceObject<'_> {
        ReferenceObject {
            sender: self.place[0].as_str(),
            file_path: self.place[1].as_str(),
        }
    }
}

impl ServiceMirror {
    /// Requests the name of an object, without waiting for the reply. A private one has none, and
    /// its role is asked before if it is not known. A previous request in the same storage is
    /// cancelled first.
    ///
    /// # Errors
    /// The application is not registered or the request could not be sent.
    pub fn start_name_related(
        &mut self,
        request: &mut RequestNameRelated,
        bus: &str,
        file_path: &str,
    ) -> Result<(), ErrorService> {
        request.address(bus, file_path);
        let source = ReferenceObject {
            sender: bus,
            file_path,
        };
        request.step = self.start_public_name(&mut request.request, source)?;
        Ok(())
    }

    /// Takes the name that the mirror already has of a public object, and notes whose it is.
    #[must_use]
    pub fn known_name_related<const N: usize>(
        &mut self,
        request: &mut RequestNameRelated,
        source: ReferenceObject<'_>,
        destination: &mut TextFixed<N>,
    ) -> bool {
        let name = self
            .mirror
            .id_of(source.sender, source.file_path)
            .and_then(|id| self.mirror.accessible_object(id))
            .filter(|view| !view.defunct() && !view.as_domain().role.is_private())
            .and_then(|view| view.as_domain().object_name);
        let Some(name) = name else {
            return false;
        };
        destination.clear();
        let _ = std::fmt::Write::write_str(destination, name);
        request.address(source.sender, source.file_path);
        self.expect_individual(&mut request.request, source);
        true
    }

    /// Whether the object of the last name is still public, and it can be said.
    #[must_use]
    pub fn is_related_public(&self, request: &RequestNameRelated) -> bool {
        self.stayed_public(&request.request, request.source())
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
        if request.step == NameStep::Role {
            let [bus, path] = &*request.place;
            let source = ReferenceObject {
                sender: bus.as_str(),
                file_path: path.as_str(),
            };
            return Ok(
                match self.follow_public_name(&mut request.request, source)? {
                    EndIndividual::InProgress => RelatedNameState::InProgress,
                    EndIndividual::Response(step) => {
                        request.step = step;
                        if step == NameStep::Refused {
                            RelatedNameState::Unsuccessful
                        } else {
                            RelatedNameState::InProgress
                        }
                    }
                    EndIndividual::Unsuccessful => RelatedNameState::Unsuccessful,
                },
            );
        }
        let end_point = self.advance_individual(&mut request.request, |correspondence| {
            copy_name(correspondence, destination)
        })?;
        Ok(match end_point {
            EndIndividual::InProgress => RelatedNameState::InProgress,
            EndIndividual::Response(true) if self.is_related_public(request) => {
                RelatedNameState::Completed
            }
            EndIndividual::Response(_) | EndIndividual::Unsuccessful => {
                RelatedNameState::Unsuccessful
            }
        })
    }

    /// Cancels the request and discards its later replies.
    pub fn cancel_name_related(&mut self, request: &mut RequestNameRelated) {
        self.cancel_individual(&mut request.request);
    }
}

pub(super) fn copy_name<const N: usize>(
    correspondence: &MessageText<'_>,
    destination: &mut TextFixed<N>,
) -> bool {
    let Some(Amount::Alternative(variant)) = only_value(correspondence) else {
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
pub(super) mod test_suite {
    use super::super::individual_query::test_suite::answer;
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
        let message_body = correspondence.message_body();
        message_body
            .open_variant(TypeUnique::new(signature_internal.as_bytes()).unwrap())
            .unwrap();
        author(message_body);
        message_body.close_variant();
        correspondence.complete().unwrap().to_vec()
    }

    // The answer about the name of an object.
    pub(in super::super) fn response_name(name: &str) -> Vec<u8> {
        response("s", |writer| writer.write_string(name).unwrap())
    }

    // Another answer may begin with a name that is not the one that was asked.
    #[test]
    fn a_name_with_something_after_it_is_not_a_name() {
        let bytes = answer("vs", None, |body| {
            body.open_variant(TypeUnique::new(b"s").unwrap()).unwrap();
            body.write_string("Before").unwrap();
            body.close_variant();
            body.write_string("more").unwrap();
        });
        let message = MessageText::decode_message(&bytes).unwrap();
        let mut name = TextFixed::<16>::new();
        let _ = std::fmt::Write::write_str(&mut name, "Total");
        assert!(!copy_name(&message, &mut name));
        assert_eq!(name.as_str(), "Total");
    }

    #[test]
    fn copies_name_and_rejects_other_property() {
        let bytes = response("s", |e| e.write_string("árbol").unwrap());
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        let mut destination = TextFixed::<4>::new();
        assert!(copy_name(&correspondence, &mut destination));
        assert_eq!(destination.as_str(), "árb");
        let bytes = response("u", |e| e.write_u32(3).unwrap());
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        assert!(!copy_name(&correspondence, &mut destination));
        assert_eq!(destination.as_str(), "árb");
    }
}
