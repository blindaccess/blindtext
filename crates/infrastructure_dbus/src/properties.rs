//! Pure construction of `Properties` requests over a borrowed buffer.
//!
//! Does not query or modify objects: it produces D-Bus calls ready to send, and decodes their
//! replies with borrowed views.

use crate::faults::ErrorCable;
use crate::input_value::{Alternative, Dictionary};
use crate::masthead::{DataFields, MessageText};
use crate::order::OrderBytes;
use crate::outgoing_message::WriterMessage;
use crate::output_writer::Writer;
use crate::responses::{ErrorResponse, open_response, require_end};
use crate::signature::{MethodSignature, TypeUnique};
use crate::string::DirectoryPath;

const INTERFACE_PROPS: &str = "org.freedesktop.DBus.Properties";

/// A property to change, with the type of its value.
#[derive(Clone, Copy, Debug)]
pub struct TypedProperty<'a> {
    pub name: &'a str,
    pub value_type: TypeUnique<'a>,
}

/// Destination and object whose properties are queried or modified.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DestinationProperties<'a> {
    pub destination: &'a str,
    pub file_path: DirectoryPath<'a>,
    pub interface: &'a str,
}

impl DestinationProperties<'_> {
    /// Builds `Properties.Get` for a property.
    ///
    /// # Errors
    /// Returns errors for name validation, serial or buffer capacity.
    pub fn get<'a>(
        &self,
        buffer_data: &'a mut [u8],
        order: OrderBytes,
        serial: u32,
        property: &str,
    ) -> Result<&'a [u8], ErrorCable> {
        let mut correspondence = self.launch(buffer_data, order, serial, "Get", b"ss")?;
        let message_body = correspondence.message_body();
        message_body.write_string(self.interface)?;
        message_body.write_string(property)?;
        correspondence.complete()
    }

    /// Builds `Properties.GetAll` for an interface.
    ///
    /// # Errors
    /// Returns errors for name validation, serial or buffer capacity.
    pub fn get_all<'a>(
        &self,
        buffer_data: &'a mut [u8],
        order: OrderBytes,
        serial: u32,
    ) -> Result<&'a [u8], ErrorCable> {
        let mut correspondence = self.launch(buffer_data, order, serial, "GetAll", b"s")?;
        correspondence.message_body().write_string(self.interface)?;
        correspondence.complete()
    }

    /// Builds `Properties.Set`; the callback must write a value of the indicated type.
    ///
    /// The writer wraps that value in a variant, and the `ssv` body signature describes the call.
    /// Before the message is returned, the body already written is walked: if the callback did not
    /// write exactly one well-formed value of the declared type, it fails instead of sending a
    /// message that the service would reject or interpret differently. It does not distinguish two
    /// types of the same size and representation, such as `i` and `u`.
    ///
    /// # Errors
    /// Returns errors for name validation, serial, capacity, the callback, or the walk of the
    /// written value.
    pub fn set<'a>(
        &self,
        buffer_data: &'a mut [u8],
        order: OrderBytes,
        serial: u32,
        property: TypedProperty<'_>,
        write_value: impl FnOnce(&mut Writer<'_>) -> Result<(), ErrorCable>,
    ) -> Result<&'a [u8], ErrorCable> {
        let mut correspondence = self.launch(buffer_data, order, serial, "Set", b"ssv")?;
        let message_body = correspondence.message_body();
        message_body.write_string(self.interface)?;
        message_body.write_string(property.name)?;
        message_body.open_variant(property.value_type)?;
        write_value(message_body)?;
        message_body.close_variant();
        let bytes = correspondence.complete()?;
        check_value_written(bytes)?;
        Ok(bytes)
    }

    fn launch<'a>(
        &self,
        buffer_data: &'a mut [u8],
        order: OrderBytes,
        serial: u32,
        member: &str,
        signature_bytes: &[u8],
    ) -> Result<WriterMessage<'a>, ErrorCable> {
        let signature = MethodSignature::new(signature_bytes)?;
        let data_fields = DataFields::call_method(
            Some(self.destination),
            self.file_path,
            INTERFACE_PROPS,
            member,
            signature,
        );
        WriterMessage::call_method(buffer_data, order, serial, &data_fields)
    }
}

/// Walks the body of a freshly built `Set`: the whole struct with `bypass`, which detects what is
/// missing or extra, and then every value inside it, which detects a malformed one.
fn check_value_written(bytes: &[u8]) -> Result<(), ErrorCable> {
    let correspondence = MessageText::decode_message(bytes)?;
    let mut input_values = correspondence.input_values();
    while let Some(jump) = input_values.bypass() {
        jump?;
    }
    correspondence.validate_input()
}

/// Reply to `Properties.Get`: the variant with the value, still undecoded.
///
/// # Errors
/// The message is not a `METHOD_RETURN` with signature `v`, or there are bytes left after the
/// variant.
pub fn decode_response_get<'a>(
    correspondence: &MessageText<'a>,
) -> Result<Alternative<'a>, ErrorResponse> {
    let mut message_body = open_response(correspondence, "v")?;
    let variant = message_body.read_variant()?;
    require_end(&message_body)?;
    Ok(variant)
}

/// Reply to `Properties.GetAll`: the dictionary from name to variant, walked lazily.
///
/// # Errors
/// The message is not a `METHOD_RETURN` with signature `a{sv}`, or there are bytes left after the
/// dictionary.
pub fn decode_response_get_all<'a>(
    correspondence: &MessageText<'a>,
) -> Result<Dictionary<'a>, ErrorResponse> {
    let mut message_body = open_response(correspondence, "a{sv}")?;
    let dictionary = message_body.read_dictionary(TypeUnique::new(b"a{sv}")?)?;
    require_end(&message_body)?;
    Ok(dictionary)
}

#[cfg(test)]
mod test_suite {
    use super::TypedProperty;
    use crate::faults::ErrorCable;
    use crate::input_value::Amount;
    use crate::masthead::{MessageText, TypeMessage};
    use crate::order::OrderBytes;
    use crate::signature::TypeUnique;
    use crate::string::DirectoryPath;

    use super::{DestinationProperties, decode_response_get, decode_response_get_all};
    use crate::masthead::{DataFields, Flags};
    use crate::outgoing_message::WriterMessage;
    use crate::responses::ErrorResponse;
    use crate::signature::MethodSignature;

    fn destination() -> DestinationProperties<'static> {
        DestinationProperties {
            destination: "org.example.Aplicacion",
            file_path: DirectoryPath::new(b"/org/example/Aplicacion").unwrap(),
            interface: "org.example.Aplicacion",
        }
    }

    fn verify_heading<'a>(
        bytes: &'a [u8],
        order: OrderBytes,
        member: &[u8],
        signature: &[u8],
    ) -> MessageText<'a> {
        let correspondence = MessageText::decode_message(bytes).unwrap();
        let masthead = correspondence.masthead();
        assert_eq!(masthead.fixed.order, order);
        assert_eq!(masthead.fixed.value_type, TypeMessage::CallMethod);
        assert_eq!(masthead.fixed.serial, 42);
        assert_eq!(
            masthead.data_fields.file_path.unwrap().bytes(),
            b"/org/example/Aplicacion"
        );
        assert_eq!(
            masthead.data_fields.destination.unwrap().bytes(),
            b"org.example.Aplicacion"
        );
        assert_eq!(
            masthead.data_fields.interface.unwrap().bytes(),
            b"org.freedesktop.DBus.Properties"
        );
        assert_eq!(masthead.data_fields.member.unwrap().bytes(), member);
        assert_eq!(masthead.data_fields.signature_body().bytes(), signature);
        correspondence
    }

    #[test]
    fn get_writes_correct_fields_and_arguments() {
        let destination = destination();
        let mut buffer_data = [0_u8; 512];
        let bytes = destination
            .get(&mut buffer_data, OrderBytes::Small, 42, "Nombre")
            .unwrap();
        let correspondence = verify_heading(bytes, OrderBytes::Small, b"Get", b"ss");
        let mut message_body = correspondence.message_body();
        assert_eq!(
            message_body.read_string().unwrap().spoken_text(),
            Ok("org.example.Aplicacion")
        );
        assert_eq!(
            message_body.read_string().unwrap().spoken_text(),
            Ok("Nombre")
        );
        assert_eq!(message_body.remaining(), 0);
    }

    #[test]
    fn get_all_writes_target_interface() {
        let destination = destination();
        let mut buffer_data = [0_u8; 512];
        let bytes = destination
            .get_all(&mut buffer_data, OrderBytes::Large, 42)
            .unwrap();
        let correspondence = verify_heading(bytes, OrderBytes::Large, b"GetAll", b"s");
        let mut message_body = correspondence.message_body();
        assert_eq!(
            message_body.read_string().unwrap().spoken_text(),
            Ok("org.example.Aplicacion")
        );
        assert_eq!(message_body.remaining(), 0);
    }

    #[test]
    fn set_writes_boolean_variant() {
        let destination = destination();
        let mut buffer_data = [0_u8; 512];
        let bytes = destination
            .set(
                &mut buffer_data,
                OrderBytes::Small,
                42,
                TypedProperty {
                    name: "Visible",
                    value_type: TypeUnique::new(b"b").unwrap(),
                },
                |output_writer| output_writer.write_boolean(true),
            )
            .unwrap();
        let correspondence = verify_heading(bytes, OrderBytes::Small, b"Set", b"ssv");
        let mut message_body = correspondence.message_body();
        assert_eq!(
            message_body.read_string().unwrap().spoken_text(),
            Ok("org.example.Aplicacion")
        );
        assert_eq!(
            message_body.read_string().unwrap().spoken_text(),
            Ok("Visible")
        );
        let variant = message_body.read_variant().unwrap();
        assert_eq!(variant.value_type().bytes(), b"b");
        assert!(matches!(variant.input_value(), Ok(Amount::Boolean(true))));
        assert_eq!(message_body.remaining(), 0);
    }

    #[test]
    fn set_writes_borrowed_string_variant() {
        let destination = destination();
        let mut buffer_data = [0_u8; 512];
        let bytes = destination
            .set(
                &mut buffer_data,
                OrderBytes::Large,
                42,
                TypedProperty {
                    name: "Nombre",
                    value_type: TypeUnique::new(b"s").unwrap(),
                },
                |output_writer| output_writer.write_string("ejemplo"),
            )
            .unwrap();
        let correspondence = verify_heading(bytes, OrderBytes::Large, b"Set", b"ssv");
        let mut message_body = correspondence.message_body();
        let _ = message_body.read_string().unwrap();
        let _ = message_body.read_string().unwrap();
        let variant = message_body.read_variant().unwrap();
        assert_eq!(variant.value_type().bytes(), b"s");
        assert!(matches!(
            variant.input_value(),
            Ok(Amount::StringValue(string)) if string.spoken_text() == Ok("ejemplo")
        ));
        assert_eq!(message_body.remaining(), 0);
    }

    #[test]
    fn propagates_insufficient_buffer_and_zero_serial() {
        let destination = destination();
        let mut compact_object = [0_u8; 8];
        assert!(matches!(
            destination.get(&mut compact_object, OrderBytes::Small, 42, "Nombre"),
            Err(ErrorCable::BufferInsufficient { .. })
        ));

        let mut sufficient = [0_u8; 512];
        assert_eq!(
            destination.get_all(&mut sufficient, OrderBytes::Small, 0),
            Err(ErrorCable::SerialZero)
        );
    }

    fn set_with(
        value_type: &[u8],
        author: impl FnOnce(&mut crate::output_writer::Writer<'_>) -> Result<(), ErrorCable>,
    ) -> Result<(), ErrorCable> {
        let mut buffer_data = [0_u8; 512];
        destination()
            .set(
                &mut buffer_data,
                OrderBytes::Small,
                42,
                TypedProperty {
                    name: "Propiedad",
                    value_type: TypeUnique::new(value_type).unwrap(),
                },
                author,
            )
            .map(|_| ())
    }

    #[test]
    fn set_rejects_callback_that_writes_nothing() {
        // Regression: before, a message came out with a variant that had no contents.
        assert!(matches!(
            set_with(b"b", |_| Ok(())),
            Err(ErrorCable::OutsideOfRange { .. })
        ));
        assert!(matches!(
            set_with(b"s", |_| Ok(())),
            Err(ErrorCable::OutsideOfRange { .. })
        ));
    }

    #[test]
    fn set_rejects_callback_that_overwrites_buffer() {
        assert!(matches!(
            set_with(b"b", |output_writer| {
                output_writer.write_boolean(true)?;
                output_writer.write_boolean(false)
            }),
            Err(ErrorCable::DataLeftovers {
                remaining_excess: 4
            })
        ));
    }

    #[test]
    fn set_rejects_value_of_wrong_type() {
        // A u32 that is neither 0 nor 1 is not a boolean.
        assert_eq!(
            set_with(b"b", |output_writer| output_writer.write_u32(7)),
            Err(ErrorCable::BooleanInvalid { input_value: 7 })
        );
        // The length of a string that does not fit in the body.
        assert!(set_with(b"s", |output_writer| output_writer.write_u32(7)).is_err());
        // An 8-byte value where a 4-byte one was declared leaves extra bytes.
        assert!(matches!(
            set_with(b"u", |output_writer| output_writer.write_u64(7)),
            Err(ErrorCable::DataLeftovers { .. })
        ));
    }

    #[test]
    fn set_accepts_well_formed_lists_and_structures() {
        set_with(b"as", |output_writer| {
            let listing = output_writer.open_list(TypeUnique::new(b"s")?)?;
            output_writer.write_string("uno")?;
            output_writer.write_string("dos")?;
            output_writer.close_list(listing)
        })
        .unwrap();
        set_with(b"(us)", |output_writer| {
            output_writer.open_structure()?;
            output_writer.write_u32(1)?;
            output_writer.write_string("x")?;
            output_writer.close_structure();
            Ok(())
        })
        .unwrap();
    }

    fn response(
        order: OrderBytes,
        signature: &[u8],
        message_body: impl FnOnce(&mut crate::output_writer::Writer<'_>),
    ) -> Vec<u8> {
        let mut buffer_data = [0_u8; 512];
        let data_fields = DataFields {
            serial_response: Some(42),
            signature: Some(MethodSignature::new(signature).unwrap()),
            ..DataFields::default()
        };
        let mut correspondence = WriterMessage::new(
            &mut buffer_data,
            order,
            (TypeMessage::ReturnMethod, Flags::default()),
            8,
            &data_fields,
        )
        .unwrap();
        message_body(correspondence.message_body());
        correspondence.complete().unwrap().to_vec()
    }

    #[test]
    fn decodes_get_response_in_both_byte_orders() {
        for order in [OrderBytes::Small, OrderBytes::Large] {
            let bytes = response(order, b"v", |message_body| {
                message_body
                    .open_variant(TypeUnique::new(b"s").unwrap())
                    .unwrap();
                message_body.write_string("valor").unwrap();
                message_body.close_variant();
            });
            let correspondence = MessageText::decode_message(&bytes).unwrap();
            let variant = decode_response_get(&correspondence).unwrap();
            assert_eq!(variant.value_type().bytes(), b"s");
            assert!(matches!(
                variant.input_value(),
                Ok(Amount::StringValue(string)) if string.spoken_text() == Ok("valor")
            ));
        }
    }

    #[test]
    fn get_rejects_wrong_signature_and_trailing_data() {
        let bytes = response(OrderBytes::Small, b"s", |message_body| {
            message_body.write_string("x").unwrap();
        });
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        assert!(matches!(
            decode_response_get(&correspondence),
            Err(ErrorResponse::SignatureUnexpected { expected_item: "v" })
        ));
        let bytes = response(OrderBytes::Small, b"v", |message_body| {
            message_body
                .open_variant(TypeUnique::new(b"b").unwrap())
                .unwrap();
            message_body.write_boolean(true).unwrap();
            message_body.close_variant();
            message_body.write_u32(1).unwrap();
        });
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        assert!(matches!(
            decode_response_get(&correspondence),
            Err(ErrorResponse::DataLeftovers {
                remaining_excess: 4
            })
        ));
    }

    #[test]
    fn decodes_get_all_reply_as_lazy_dictionary() {
        for order in [OrderBytes::Small, OrderBytes::Large] {
            let bytes = response(order, b"a{sv}", |message_body| {
                let listing = message_body
                    .open_list(TypeUnique::new(b"a{sv}").unwrap().element().unwrap())
                    .unwrap();
                for (keycode, input_value) in [("Activo", true), ("Visible", false)] {
                    message_body
                        .line_up(crate::alignment::Alignment::Eight)
                        .unwrap();
                    message_body.write_string(keycode).unwrap();
                    message_body
                        .open_variant(TypeUnique::new(b"b").unwrap())
                        .unwrap();
                    message_body.write_boolean(input_value).unwrap();
                    message_body.close_variant();
                }
                message_body.close_list(listing).unwrap();
            });
            let correspondence = MessageText::decode_message(&bytes).unwrap();
            let mut discovered_items = Vec::new();
            for input_entry in decode_response_get_all(&correspondence).unwrap() {
                let (Amount::StringValue(keycode), Amount::Alternative(variant)) =
                    input_entry.unwrap()
                else {
                    panic!("entrada inesperada");
                };
                let Amount::Boolean(input_value) = variant.input_value().unwrap() else {
                    panic!("valor inesperado");
                };
                discovered_items.push((keycode.spoken_text().unwrap().to_owned(), input_value));
            }
            assert_eq!(
                discovered_items,
                vec![("Activo".to_owned(), true), ("Visible".to_owned(), false)]
            );
        }
    }

    #[test]
    fn get_all_accepts_empty_dictionary_and_rejects_other_signatures() {
        let bytes = response(OrderBytes::Small, b"a{sv}", |message_body| {
            let listing = message_body
                .open_list(TypeUnique::new(b"a{sv}").unwrap().element().unwrap())
                .unwrap();
            message_body.close_list(listing).unwrap();
        });
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        assert_eq!(decode_response_get_all(&correspondence).unwrap().count(), 0);

        let bytes = response(OrderBytes::Small, b"a{ss}", |message_body| {
            let listing = message_body
                .open_list(TypeUnique::new(b"a{ss}").unwrap().element().unwrap())
                .unwrap();
            message_body.close_list(listing).unwrap();
        });
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        assert!(matches!(
            decode_response_get_all(&correspondence),
            Err(ErrorResponse::SignatureUnexpected {
                expected_item: "a{sv}"
            })
        ));
    }
}
