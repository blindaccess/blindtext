//! The questions about a format, which are asked again if the connection had no room for them.

use std::time::Instant;

use application_layer::queries::QueryRefusal;
use domain::ReferenceObject;

use super::super::individual_query::MethodIndividual;
use super::{Phase, RequestAttributesCharacter};
use crate::batch::{ArgumentsBatch, INTERFACE_PROPERTIES, METHOD_PROPERTIES_GET};
use crate::generated::constants::{
    INTERFACE_ORG_A11Y_ATSPI_TEXT, METHOD_ORG_A11Y_ATSPI_TEXT_GET_ATTRIBUTE_RUN,
    PROPERTY_ORG_A11Y_ATSPI_TEXT_CARET_OFFSET,
};
use crate::service::ServiceMirror;

impl ServiceMirror {
    // Ask where the cursor is, or leave it for when there is room.
    pub(super) fn ask_position(
        &mut self,
        request: &mut RequestAttributesCharacter,
        accessible_object: ReferenceObject<'_>,
        until: Instant,
    ) -> Result<(), QueryRefusal> {
        request.range_segment = None;
        let sent = self.send_individual(
            &mut request.individual,
            accessible_object,
            MethodIndividual {
                interface: INTERFACE_PROPERTIES,
                member: METHOD_PROPERTIES_GET,
                call_arguments: ArgumentsBatch::TwoTexts(
                    INTERFACE_ORG_A11Y_ATSPI_TEXT,
                    PROPERTY_ORG_A11Y_ATSPI_TEXT_CARET_OFFSET,
                ),
            },
        );
        request.phase = if waits_for_room(sent, until)? {
            Phase::AskPosition(until)
        } else {
            Phase::Position
        };
        Ok(())
    }

    // Ask for the format of a place, or leave it for when there is room.
    pub(super) fn ask_format(
        &mut self,
        request: &mut RequestAttributesCharacter,
        accessible_object: ReferenceObject<'_>,
        (item_position, until): (i32, Instant),
    ) -> Result<(), QueryRefusal> {
        request.range_segment = None;
        let sent = self.send_individual(
            &mut request.individual,
            accessible_object,
            MethodIndividual {
                interface: INTERFACE_ORG_A11Y_ATSPI_TEXT,
                member: METHOD_ORG_A11Y_ATSPI_TEXT_GET_ATTRIBUTE_RUN,
                call_arguments: ArgumentsBatch::DisplacementWithDefaults(item_position),
            },
        );
        request.phase = if waits_for_room(sent, until)? {
            Phase::AskFormat(item_position, until)
        } else {
            Phase::Format(item_position)
        };
        Ok(())
    }
}

// Tell whether a question has to be asked again, because only the room was missing.
fn waits_for_room(sent: Result<(), QueryRefusal>, until: Instant) -> Result<bool, QueryRefusal> {
    match sent {
        Err(refusal) if refusal.lacks_room() && Instant::now() < until => Ok(true),
        sent => sent.map(|()| false),
    }
}

#[cfg(all(test, target_os = "linux"))]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use application_layer::queries::{AskedFormat, FormatQueries, Reply};
    use infrastructure_dbus::TypeUnique;

    use super::*;
    use crate::service::scripted::{
        APPLICATION, TIMEOUT, empty_connection, fill_connection, reader_with,
    };
    use crate::tests_common::fake_peer::{Call, answer};

    // A text whose cursor is in the middle of a bold run.
    fn bold_text(call: &Call, stream: &mut std::os::unix::net::UnixStream) {
        match call.member.as_str() {
            "Get" => answer(stream, call.serial, Some("v"), |body| {
                body.open_variant(TypeUnique::new(b"i").unwrap()).unwrap();
                body.write_i32(4).unwrap();
                body.close_variant();
            }),
            "GetAttributeRun" => answer(stream, call.serial, Some("a{ss}ii"), |body| {
                let list = body.open_list(TypeUnique::new(b"(ss)").unwrap()).unwrap();
                body.open_structure().unwrap();
                body.write_string("weight").unwrap();
                body.write_string("700").unwrap();
                body.close_structure();
                body.close_list(list).unwrap();
                body.write_i32(2).unwrap();
                body.write_i32(6).unwrap();
            }),
            _ => {}
        }
    }

    // The question about the cursor or the one about the format does not fit among the ones in flight,
    // and the user hears the format all the same.
    #[test]
    fn a_format_without_room_is_asked_again() {
        let source = ReferenceObject {
            sender: APPLICATION,
            path: "/text",
        };
        for knows_position in [false, true] {
            let (_bus, mut service) = reader_with(bold_text);
            let mut request = RequestAttributesCharacter::new();
            let others = fill_connection(&mut service);
            if knows_position {
                service.start_segment_attributes(&mut request, source, 4)
            } else {
                service.start_attributes_character(&mut request, source)
            }
            .unwrap();
            let waits = service.advance_attributes_character(&mut request, source);
            assert_eq!(waits.unwrap(), Reply::Pending);
            empty_connection(&mut service, others);
            let limit = Instant::now() + TIMEOUT;
            while service
                .advance_attributes_character(&mut request, source)
                .unwrap()
                == Reply::Pending
            {
                assert!(Instant::now() < limit, "the format does not come");
            }
            let segment = request.take_segment().unwrap();
            assert_eq!(segment.value_format.typography.weight, Some(700));
        }
    }
}
