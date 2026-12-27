//! Decoders for bus and property replies, with borrowed views.
//!
//! Each function receives the already-decoded message and returns data borrowed from its buffer: it
//! does not copy or reserve. It does not check the reply serial, because matching replies to
//! requests belongs to the connection loop. It only checks the message type, the signature, and
//! that no bytes are left over.

use thiserror::Error;

use crate::faults::ErrorCable;
use crate::masthead::{MessageText, TypeMessage};
use crate::names::validate_name_bus;
use crate::screen_reader::Reader;

/// Error interpreting the reply to a call.
#[derive(Clone, Copy, Debug, Error, PartialEq, Eq)]
pub enum ErrorResponse {
    #[error(transparent)]
    Cable(#[from] ErrorCable),
    #[error("el mensaje no es una respuesta de método")]
    NoIsResponse,
    /// The other end replied with an `ERROR`. The name is in `campos.nombre_error` of the header,
    /// and the text, if there is one, is in the body.
    #[error("el otro extremo contestó con un mensaje de error")]
    ErrorRemote,
    #[error("la respuesta debía tener la firma {expected_item}")]
    SignatureUnexpected { expected_item: &'static str },
    #[error("sobran {remaining_excess} bytes después de la respuesta")]
    DataLeftovers { remaining_excess: usize },
    #[error("el código {input_value} no existe en esta respuesta")]
    CodeUnknown { input_value: u32 },
    #[error("el nombre recibido no es un nombre único de conexión")]
    NameUniqueInvalid,
    #[error("el identificador de máquina no tiene 32 dígitos hexadecimales")]
    IdentifierMachineInvalid,
}

/// Result of `RequestName`, per the bus specification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResponseRequestName {
    /// 1: the connection is now the primary owner of the name.
    OwnerPrimary,
    /// 2: the name has an owner and the connection was left in the waiting queue.
    InQueue,
    /// 3: the name has an owner and queueing was not accepted.
    Exists,
    /// 4: the connection already was the primary owner.
    AlreadyIsOwner,
}

/// Result of `ReleaseName`, per the bus specification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResponseReleaseName {
    /// 1: the name was released.
    Freed,
    /// 2: the name has no owner.
    Nonexistent,
    /// 3: the name belongs to another connection.
    NoIsOwner,
}

/// Checks that the message is a `METHOD_RETURN` with the requested signature and returns its body.
pub(crate) fn open_response<'a>(
    correspondence: &MessageText<'a>,
    signature: &'static str,
) -> Result<Reader<'a>, ErrorResponse> {
    let masthead = correspondence.masthead();
    match masthead.fixed.value_type {
        TypeMessage::ReturnMethod => {}
        TypeMessage::Error => return Err(ErrorResponse::ErrorRemote),
        _ => return Err(ErrorResponse::NoIsResponse),
    }
    if masthead.data_fields.signature_body().bytes() != signature.as_bytes() {
        return Err(ErrorResponse::SignatureUnexpected {
            expected_item: signature,
        });
    }
    Ok(correspondence.message_body())
}

/// Fails if anything is left in the body after the last value.
pub(crate) fn require_end(message_body: &Reader<'_>) -> Result<(), ErrorResponse> {
    match message_body.remaining() {
        0 => Ok(()),
        remaining_excess => Err(ErrorResponse::DataLeftovers { remaining_excess }),
    }
}

/// Reply with no body: `AddMatch`, `RemoveMatch` and `Properties.Set`.
///
/// # Errors
/// The message is not a `METHOD_RETURN`, or it has a body.
pub fn decode_response_empties(correspondence: &MessageText<'_>) -> Result<(), ErrorResponse> {
    let message_body = open_response(correspondence, "")?;
    require_end(&message_body)
}

/// Reply to `Hello`: the unique name the bus assigned to the connection, for example `:1.42`.
///
/// # Errors
/// The message is not a `METHOD_RETURN` with signature `s`, the text is not UTF-8, or the name is
/// not a valid unique name.
pub fn decode_response_hello<'a>(
    correspondence: &MessageText<'a>,
) -> Result<&'a str, ErrorResponse> {
    let object_name = read_name(correspondence)?;
    if !object_name.starts_with(':') {
        return Err(ErrorResponse::NameUniqueInvalid);
    }
    Ok(object_name)
}

/// Reply to `GetNameOwner`: the unique name of the owner, or `org.freedesktop.DBus` if the bus
/// itself is asked about.
///
/// # Errors
/// The message is not a `METHOD_RETURN` with signature `s`, the text is not UTF-8, or it is not a
/// valid bus name.
pub fn decode_response_get_name_owner<'a>(
    correspondence: &MessageText<'a>,
) -> Result<&'a str, ErrorResponse> {
    read_name(correspondence)
}

/// respuesta a `NameHasOwner`.
///
/// # Errors
/// The message is not a `METHOD_RETURN` with signature `b`, the boolean is invalid, or bytes are
/// left over.
pub fn decode_response_name_has_owner(
    correspondence: &MessageText<'_>,
) -> Result<bool, ErrorResponse> {
    let mut message_body = open_response(correspondence, "b")?;
    let has_owner = message_body.read_boolean()?;
    require_end(&message_body)?;
    Ok(has_owner)
}

/// respuesta a `RequestName`.
///
/// # Errors
/// The message is not a `METHOD_RETURN` with signature `u`, bytes are left over, or the code is not
/// 1 to 4.
pub fn decode_response_request_name(
    correspondence: &MessageText<'_>,
) -> Result<ResponseRequestName, ErrorResponse> {
    match read_code(correspondence)? {
        1 => Ok(ResponseRequestName::OwnerPrimary),
        2 => Ok(ResponseRequestName::InQueue),
        3 => Ok(ResponseRequestName::Exists),
        4 => Ok(ResponseRequestName::AlreadyIsOwner),
        input_value => Err(ErrorResponse::CodeUnknown { input_value }),
    }
}

/// respuesta a `ReleaseName`.
///
/// # Errors
/// The message is not a `METHOD_RETURN` with signature `u`, bytes are left over, or the code is not
/// 1 to 3.
pub fn decode_response_release_name(
    correspondence: &MessageText<'_>,
) -> Result<ResponseReleaseName, ErrorResponse> {
    match read_code(correspondence)? {
        1 => Ok(ResponseReleaseName::Freed),
        2 => Ok(ResponseReleaseName::Nonexistent),
        3 => Ok(ResponseReleaseName::NoIsOwner),
        input_value => Err(ErrorResponse::CodeUnknown { input_value }),
    }
}

fn read_code(correspondence: &MessageText<'_>) -> Result<u32, ErrorResponse> {
    let mut message_body = open_response(correspondence, "u")?;
    let source_code = message_body.read_u32()?;
    require_end(&message_body)?;
    Ok(source_code)
}

/// PID or UID reported by `GetConnectionUnixProcessID` or `GetConnectionUnixUser`. Zero is valid
/// for a UID; the policy that consumes a PID must reject it. This decodes the value and does not
/// vouch for the identity or trustworthiness of the process.
/// # Errors
/// Rejects message type, signature and leftover data, as the other replies do.
pub fn decode_response_credential_unix(
    correspondence: &MessageText<'_>,
) -> Result<u32, ErrorResponse> {
    read_code(correspondence)
}

fn read_name<'a>(correspondence: &MessageText<'a>) -> Result<&'a str, ErrorResponse> {
    let mut message_body = open_response(correspondence, "s")?;
    let object_name = message_body.read_string()?;
    require_end(&message_body)?;
    validate_name_bus(object_name.bytes())?;
    Ok(object_name.spoken_text()?)
}

#[cfg(test)]
mod test_suite {
    use super::*;
    use crate::masthead::{DataFields, Flags};
    use crate::order::OrderBytes;
    use crate::outgoing_message::WriterMessage;
    use crate::signature::MethodSignature;
    use crate::string::DirectoryPath;

    /// Builds a reply with the body written by `cuerpo`.
    fn response(
        order: OrderBytes,
        value_type: TypeMessage,
        signature: &[u8],
        message_body: impl FnOnce(&mut crate::output_writer::Writer<'_>),
    ) -> Vec<u8> {
        let mut buffer_data = [0_u8; 512];
        let data_fields = DataFields {
            serial_response: Some(7),
            name_error: (value_type == TypeMessage::Error)
                .then(|| crate::string::StringValue::of_text("org.example.Error")),
            signature: Some(MethodSignature::new_instance(signature).unwrap()),
            ..DataFields::default()
        };
        let mut correspondence = WriterMessage::new_item(
            &mut buffer_data,
            order,
            value_type,
            Flags::default(),
            9,
            &data_fields,
        )
        .unwrap();
        message_body(correspondence.message_body());
        correspondence.complete().unwrap().to_vec()
    }

    fn with_string(order: OrderBytes, spoken_text: &str) -> Vec<u8> {
        response(order, TypeMessage::ReturnMethod, b"s", |message_body| {
            message_body.write_string(spoken_text).unwrap();
        })
    }

    fn with_number(order: OrderBytes, number: u32) -> Vec<u8> {
        response(order, TypeMessage::ReturnMethod, b"u", |message_body| {
            message_body.write_u32(number).unwrap();
        })
    }

    const COMMANDS: [OrderBytes; 2] = [OrderBytes::Small, OrderBytes::Large];

    #[test]
    fn unix_credentials_preserve_value_and_reject_wrong_signature_or_trailing_data() {
        for order in COMMANDS {
            for input_value in [0, 1, 1000, u32::MAX] {
                let bytes = with_number(order, input_value);
                let correspondence = MessageText::decode_message(&bytes).unwrap();
                assert_eq!(
                    decode_response_credential_unix(&correspondence),
                    Ok(input_value)
                );
            }
            let bytes = with_string(order, "1000");
            let correspondence = MessageText::decode_message(&bytes).unwrap();
            assert!(matches!(
                decode_response_credential_unix(&correspondence),
                Err(ErrorResponse::SignatureUnexpected { expected_item: "u" })
            ));
            let bytes = response(order, TypeMessage::ReturnMethod, b"u", |message_body| {
                message_body.write_u32(1000).unwrap();
                message_body.write_u32(42).unwrap();
            });
            let correspondence = MessageText::decode_message(&bytes).unwrap();
            assert_eq!(
                decode_response_credential_unix(&correspondence),
                Err(ErrorResponse::DataLeftovers {
                    remaining_excess: 4
                })
            );
            let bytes = response(order, TypeMessage::Error, b"u", |message_body| {
                message_body.write_u32(1000).unwrap();
            });
            let correspondence = MessageText::decode_message(&bytes).unwrap();
            assert_eq!(
                decode_response_credential_unix(&correspondence),
                Err(ErrorResponse::ErrorRemote)
            );
        }
    }

    #[test]
    fn hello_returns_borrowed_unique_name() {
        for order in COMMANDS {
            let bytes = with_string(order, ":1.42");
            let correspondence = MessageText::decode_message(&bytes).unwrap();
            assert_eq!(decode_response_hello(&correspondence), Ok(":1.42"));
        }
    }

    #[test]
    fn hello_rejects_name_that_is_not_unique_or_not_owned_on_bus() {
        let bytes = with_string(OrderBytes::Small, "org.example.Servicio");
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        assert_eq!(
            decode_response_hello(&correspondence),
            Err(ErrorResponse::NameUniqueInvalid)
        );
        let bytes = with_string(OrderBytes::Small, ":");
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        assert!(matches!(
            decode_response_hello(&correspondence),
            Err(ErrorResponse::Cable(ErrorCable::NameBusInvalid))
        ));
    }

    #[test]
    fn get_name_owner_accepts_the_bus_itself() {
        for spoken_text in [":1.2", "org.freedesktop.DBus"] {
            let bytes = with_string(OrderBytes::Large, spoken_text);
            let correspondence = MessageText::decode_message(&bytes).unwrap();
            assert_eq!(
                decode_response_get_name_owner(&correspondence),
                Ok(spoken_text)
            );
        }
        let bytes = with_string(OrderBytes::Large, "sin punto");
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        assert!(decode_response_get_name_owner(&correspondence).is_err());
    }

    #[test]
    fn name_has_owner_decodes_both_values_and_rejects_invalid_booleans() {
        for order in COMMANDS {
            for anticipated in [false, true] {
                let bytes = response(order, TypeMessage::ReturnMethod, b"b", |message_body| {
                    message_body.write_boolean(anticipated).unwrap();
                });
                let correspondence = MessageText::decode_message(&bytes).unwrap();
                assert_eq!(
                    decode_response_name_has_owner(&correspondence),
                    Ok(anticipated)
                );
            }
        }
        let bytes = response(
            OrderBytes::Small,
            TypeMessage::ReturnMethod,
            b"b",
            |message_body| message_body.write_u32(2).unwrap(),
        );
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        assert_eq!(
            decode_response_name_has_owner(&correspondence),
            Err(ErrorResponse::Cable(ErrorCable::BooleanInvalid {
                input_value: 2
            }))
        );
    }

    #[test]
    fn request_name_covers_four_codes_and_rejects_others() {
        let expected_values = [
            (1, ResponseRequestName::OwnerPrimary),
            (2, ResponseRequestName::InQueue),
            (3, ResponseRequestName::Exists),
            (4, ResponseRequestName::AlreadyIsOwner),
        ];
        for order in COMMANDS {
            for (source_code, anticipated) in expected_values {
                let bytes = with_number(order, source_code);
                let correspondence = MessageText::decode_message(&bytes).unwrap();
                assert_eq!(
                    decode_response_request_name(&correspondence),
                    Ok(anticipated)
                );
            }
        }
        for input_value in [0, 5, u32::MAX] {
            let bytes = with_number(OrderBytes::Small, input_value);
            let correspondence = MessageText::decode_message(&bytes).unwrap();
            assert_eq!(
                decode_response_request_name(&correspondence),
                Err(ErrorResponse::CodeUnknown { input_value })
            );
        }
    }

    #[test]
    fn release_name_covers_three_codes_and_rejects_others() {
        let expected_values = [
            (1, ResponseReleaseName::Freed),
            (2, ResponseReleaseName::Nonexistent),
            (3, ResponseReleaseName::NoIsOwner),
        ];
        for order in COMMANDS {
            for (source_code, anticipated) in expected_values {
                let bytes = with_number(order, source_code);
                let correspondence = MessageText::decode_message(&bytes).unwrap();
                assert_eq!(
                    decode_response_release_name(&correspondence),
                    Ok(anticipated)
                );
            }
        }
        for input_value in [0, 4] {
            let bytes = with_number(OrderBytes::Large, input_value);
            let correspondence = MessageText::decode_message(&bytes).unwrap();
            assert_eq!(
                decode_response_release_name(&correspondence),
                Err(ErrorResponse::CodeUnknown { input_value })
            );
        }
    }

    #[test]
    fn empty_response_requires_empty_body() {
        let bytes = response(OrderBytes::Small, TypeMessage::ReturnMethod, b"", |_| {});
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        assert_eq!(decode_response_empties(&correspondence), Ok(()));
        let bytes = with_number(OrderBytes::Small, 1);
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        assert_eq!(
            decode_response_empties(&correspondence),
            Err(ErrorResponse::SignatureUnexpected { expected_item: "" })
        );
    }

    #[test]
    fn distinguishes_remote_errors_wrong_signatures_and_nonreply_messages() {
        let bytes = response(
            OrderBytes::Small,
            TypeMessage::Error,
            b"s",
            |message_body| {
                message_body.write_string("fallo").unwrap();
            },
        );
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        assert_eq!(
            decode_response_hello(&correspondence),
            Err(ErrorResponse::ErrorRemote)
        );

        let bytes = with_number(OrderBytes::Small, 1);
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        assert_eq!(
            decode_response_hello(&correspondence),
            Err(ErrorResponse::SignatureUnexpected { expected_item: "s" })
        );
        assert_eq!(
            decode_response_name_has_owner(&correspondence),
            Err(ErrorResponse::SignatureUnexpected { expected_item: "b" })
        );

        let mut buffer_data = [0_u8; 256];
        let data_fields = DataFields::event_signal(
            DirectoryPath::new_instance(b"/org/example").unwrap(),
            "org.example.I",
            "S",
            MethodSignature::new_instance(b"s").unwrap(),
        );
        let mut event_signal =
            WriterMessage::event_signal(&mut buffer_data, OrderBytes::Small, 3, &data_fields)
                .unwrap();
        event_signal.message_body().write_string(":1.1").unwrap();
        let bytes = event_signal.complete().unwrap().to_vec();
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        assert_eq!(
            decode_response_hello(&correspondence),
            Err(ErrorResponse::NoIsResponse)
        );
    }

    #[test]
    fn rejects_trailing_bytes_and_corrupt_names() {
        let bytes = response(
            OrderBytes::Small,
            TypeMessage::ReturnMethod,
            b"u",
            |message_body| {
                message_body.write_u32(1).unwrap();
                message_body.write_u32(0).unwrap();
            },
        );
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        assert_eq!(
            decode_response_request_name(&correspondence),
            Err(ErrorResponse::DataLeftovers {
                remaining_excess: 4
            })
        );

        let mut bytes = with_string(OrderBytes::Small, ":1.2");
        let startup_state = MessageText::decode_message(&bytes)
            .unwrap()
            .masthead()
            .fixed
            .start_body;
        bytes[startup_state + 5] = 0xff;
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        assert!(matches!(
            decode_response_hello(&correspondence),
            Err(ErrorResponse::Cable(_))
        ));
    }
}
