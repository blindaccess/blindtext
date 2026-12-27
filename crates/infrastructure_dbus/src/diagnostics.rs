//! Pure construction of the diagnostic calls to any object: `Peer` and `Introspectable`.
//!
//! Produces messages over a borrowed buffer and decodes its replies with borrowed views. It neither
//! sends nor waits for anything. They serve any service or, without a destination, a direct
//! connection between peers.

use crate::faults::ErrorCable;
use crate::masthead::{DataFields, MessageText};
use crate::order::OrderBytes;
use crate::outgoing_message::WriterMessage;
use crate::responses::{ErrorResponse, decode_response_empties, open_response, require_end};
use crate::signature::MethodSignature;
use crate::string::DirectoryPath;

const INTERFACE_PEER: &str = "org.freedesktop.DBus.Peer";
const INTERFACE_INTROSPECTABLE: &str = "org.freedesktop.DBus.Introspectable";
/// Length of the machine identifier: 128 bits in hexadecimal.
const LONG_ID_MACHINE: usize = 32;

/// Object to which the diagnostic calls are made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObjectDiagnostic<'a> {
    /// Service name; `None` on a direct connection, which carries no destination.
    pub destination: Option<&'a str>,
    pub file_path: DirectoryPath<'a>,
}

impl ObjectDiagnostic<'_> {
    /// Builds `Peer.Ping`, which takes no arguments and replies empty.
    ///
    /// # Errors
    /// Returns errors for name validation, serial or buffer capacity.
    pub fn ping<'a>(
        &self,
        buffer_data: &'a mut [u8],
        order: OrderBytes,
        serial: u32,
    ) -> Result<&'a [u8], ErrorCable> {
        self.author(buffer_data, order, serial, INTERFACE_PEER, "Ping")
    }

    /// Builds `Peer.GetMachineId`, which replies with an `s` of 32 hexadecimal digits.
    ///
    /// # Errors
    /// Returns errors for name validation, serial or buffer capacity.
    pub fn machine_id<'a>(
        &self,
        buffer_data: &'a mut [u8],
        order: OrderBytes,
        serial: u32,
    ) -> Result<&'a [u8], ErrorCable> {
        self.author(buffer_data, order, serial, INTERFACE_PEER, "GetMachineId")
    }

    /// Builds `Introspectable.Introspect`, which replies with an `s` holding the object's xml.
    ///
    /// # Errors
    /// Returns errors for name validation, serial or buffer capacity.
    pub fn introspect<'a>(
        &self,
        buffer_data: &'a mut [u8],
        order: OrderBytes,
        serial: u32,
    ) -> Result<&'a [u8], ErrorCable> {
        self.author(
            buffer_data,
            order,
            serial,
            INTERFACE_INTROSPECTABLE,
            "Introspect",
        )
    }

    fn author<'a>(
        &self,
        buffer_data: &'a mut [u8],
        order: OrderBytes,
        serial: u32,
        interface: &str,
        member: &str,
    ) -> Result<&'a [u8], ErrorCable> {
        let data_fields = DataFields::call_method(
            self.destination,
            self.file_path,
            interface,
            member,
            MethodSignature::EMPTIES,
        );
        WriterMessage::call_method(buffer_data, order, serial, &data_fields)?.complete()
    }
}

/// Reply to `Peer.Ping`: empty.
///
/// # Errors
/// The message is not a `METHOD_RETURN`, or it has a body.
pub fn decode_response_ping(correspondence: &MessageText<'_>) -> Result<(), ErrorResponse> {
    decode_response_empties(correspondence)
}

/// Reply to `Peer.GetMachineId`: the identifier, borrowed from the buffer.
///
/// # Errors
/// The message is not a `METHOD_RETURN` with signature `s`, the text is not UTF-8, does not have 32
/// lowercase hexadecimal digits, or has leftover bytes.
pub fn decode_response_machine_id<'a>(
    correspondence: &MessageText<'a>,
) -> Result<&'a str, ErrorResponse> {
    let mut message_body = open_response(correspondence, "s")?;
    let string = message_body.read_string()?;
    require_end(&message_body)?;
    let bytes = string.bytes();
    let valid_state = bytes.len() == LONG_ID_MACHINE
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(byte));
    if !valid_state {
        return Err(ErrorResponse::IdentifierMachineInvalid);
    }
    Ok(string.spoken_text()?)
}

/// Reply to `Introspectable.Introspect`: the xml as text borrowed from the buffer, without copying
/// it.
///
/// It does not interpret the xml. The service may return any UTF-8 text.
///
/// # Errors
/// The message is not a `METHOD_RETURN` with signature `s`, the text is not UTF-8, or there are
/// leftover bytes.
pub fn decode_response_introspect<'a>(
    correspondence: &MessageText<'a>,
) -> Result<&'a str, ErrorResponse> {
    let mut message_body = open_response(correspondence, "s")?;
    let string = message_body.read_string()?;
    require_end(&message_body)?;
    Ok(string.spoken_text()?)
}

#[cfg(test)]
mod test_suite {
    use super::*;
    use crate::masthead::{Flags, TypeMessage};
    use crate::string::StringValue;

    const COMMANDS: [OrderBytes; 2] = [OrderBytes::Small, OrderBytes::Large];
    const ID: &str = "0123456789abcdef0123456789abcdef";

    fn accessible_object(destination: Option<&str>) -> ObjectDiagnostic<'_> {
        ObjectDiagnostic {
            destination,
            file_path: DirectoryPath::new_instance(b"/org/blindtext/Test").unwrap(),
        }
    }

    fn response(order: OrderBytes, signature: &[u8], spoken_text: Option<&str>) -> Vec<u8> {
        let mut buffer_data = [0_u8; 256];
        let data_fields = DataFields {
            serial_response: Some(7),
            signature: Some(MethodSignature::new_instance(signature).unwrap()),
            ..DataFields::default()
        };
        let mut correspondence = WriterMessage::new_item(
            &mut buffer_data,
            order,
            TypeMessage::ReturnMethod,
            Flags::default(),
            9,
            &data_fields,
        )
        .unwrap();
        if let Some(spoken_text) = spoken_text {
            correspondence
                .message_body()
                .write_string(spoken_text)
                .unwrap();
        }
        correspondence.complete().unwrap().to_vec()
    }

    #[test]
    fn calls_include_interface_member_destination_and_empty_signature() {
        for order in COMMANDS {
            for destination in [Some("org.example.Servicio"), None] {
                let mut buffer_data = [0_u8; 256];
                let o = accessible_object(destination);
                let cases = [
                    (
                        o.ping(&mut buffer_data, order, 3).map(<[u8]>::to_vec),
                        "Ping",
                    ),
                    (
                        o.machine_id(&mut buffer_data, order, 3).map(<[u8]>::to_vec),
                        "GetMachineId",
                    ),
                    (
                        o.introspect(&mut buffer_data, order, 3).map(<[u8]>::to_vec),
                        "Introspect",
                    ),
                ];
                for (bytes, member) in cases {
                    let bytes = bytes.unwrap();
                    let correspondence = MessageText::decode_message(&bytes).unwrap();
                    let data_fields = &correspondence.masthead().data_fields;
                    assert_eq!(data_fields.member.unwrap().bytes(), member.as_bytes());
                    assert_eq!(data_fields.signature_body().bytes(), b"");
                    assert_eq!(
                        data_fields
                            .destination
                            .map(crate::string::StringValue::bytes),
                        destination.map(str::as_bytes)
                    );
                    let interface = data_fields.interface.unwrap().bytes();
                    let expected_item = if member == "Introspect" {
                        INTERFACE_INTROSPECTABLE
                    } else {
                        INTERFACE_PEER
                    };
                    assert_eq!(interface, expected_item.as_bytes());
                    assert_eq!(correspondence.message_body().remaining(), 0);
                }
            }
        }
    }

    #[test]
    fn propagates_zero_serial_and_insufficient_buffer() {
        let mut compact_object = [0_u8; 8];
        assert!(matches!(
            accessible_object(None).ping(&mut compact_object, OrderBytes::Small, 1),
            Err(ErrorCable::BufferInsufficient { .. })
        ));
        let mut buffer_data = [0_u8; 256];
        assert_eq!(
            accessible_object(None).ping(&mut buffer_data, OrderBytes::Small, 0),
            Err(ErrorCable::SerialZero)
        );
    }

    #[test]
    fn ping_accepts_empty_and_rejects_body() {
        for order in COMMANDS {
            let bytes = response(order, b"", None);
            assert_eq!(
                decode_response_ping(&MessageText::decode_message(&bytes).unwrap()),
                Ok(())
            );
            let bytes = response(order, b"s", Some("x"));
            assert!(decode_response_ping(&MessageText::decode_message(&bytes).unwrap()).is_err());
        }
    }

    #[test]
    fn machine_id_returns_borrowed_text() {
        for order in COMMANDS {
            let bytes = response(order, b"s", Some(ID));
            let correspondence = MessageText::decode_message(&bytes).unwrap();
            assert_eq!(decode_response_machine_id(&correspondence), Ok(ID));
        }
    }

    #[test]
    fn machine_id_rejects_invalid_length_and_characters() {
        for spoken_text in [
            "",
            "abc",
            "0123456789ABCDEF0123456789ABCDEF",
            &ID.replace('0', "g"),
        ] {
            let bytes = response(OrderBytes::Small, b"s", Some(spoken_text));
            let correspondence = MessageText::decode_message(&bytes).unwrap();
            assert_eq!(
                decode_response_machine_id(&correspondence),
                Err(ErrorResponse::IdentifierMachineInvalid)
            );
        }
        let bytes = response(OrderBytes::Small, b"", None);
        assert!(decode_response_machine_id(&MessageText::decode_message(&bytes).unwrap()).is_err());
    }

    #[test]
    fn introspect_returns_borrowed_xml_without_copying() {
        let xml = "<node><interface name=\"org.example.I\"/></node>";
        for order in COMMANDS {
            let bytes = response(order, b"s", Some(xml));
            let correspondence = MessageText::decode_message(&bytes).unwrap();
            let spoken_text = decode_response_introspect(&correspondence).unwrap();
            assert_eq!(spoken_text, xml);
            // The text points inside the message buffer.
            let range_extent = bytes.as_ptr_range();
            assert!(range_extent.contains(&spoken_text.as_ptr()));
        }
    }

    #[test]
    fn introspection_rejects_bad_signature_error_and_extra_body() {
        let bytes = response(OrderBytes::Small, b"", None);
        assert!(decode_response_introspect(&MessageText::decode_message(&bytes).unwrap()).is_err());
        let bytes = response(OrderBytes::Small, b"u", None);
        assert!(decode_response_introspect(&MessageText::decode_message(&bytes).unwrap()).is_err());

        // a whole text with one more byte after it
        let mut bytes = response(OrderBytes::Small, b"s", Some("<node/>"));
        let decode = |bytes: &[u8]| {
            let message = MessageText::decode_message(bytes).unwrap();
            decode_response_introspect(&message).map(str::to_owned)
        };
        assert_eq!(decode(&bytes).unwrap(), "<node/>");
        let length = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
        bytes[4..8].copy_from_slice(&(length + 1).to_le_bytes());
        bytes.push(b'x');
        assert!(decode(&bytes).is_err());

        // an error that explains itself with a text
        let fields = DataFields {
            serial_response: Some(7),
            name_error: Some(StringValue::of_text("org.example.Error")),
            signature: Some(MethodSignature::new_instance(b"s").unwrap()),
            ..DataFields::default()
        };
        let mut buffer = [0_u8; 256];
        let (order, flags) = (OrderBytes::Small, Flags::default());
        let mut message =
            WriterMessage::new_item(&mut buffer, order, TypeMessage::Error, flags, 9, &fields)
                .unwrap();
        message.message_body().write_string("<node/>").unwrap();
        let bytes = message.complete().unwrap();
        assert!(matches!(
            decode_response_introspect(&MessageText::decode_message(bytes).unwrap()),
            Err(ErrorResponse::ErrorRemote)
        ));
    }
}
