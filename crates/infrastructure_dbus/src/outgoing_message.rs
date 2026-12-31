//! Builds complete messages: the header is written first, and the body length is filled in when
//! finished.

use crate::alignment::Alignment;
use crate::faults::ErrorCable;
use crate::masthead::{
    DataFields, FIELD_DESCRIPTORS, FIELD_DESTINATION, FIELD_INTERFACE, FIELD_MEMBER,
    FIELD_NAME_ERROR, FIELD_PATH, FIELD_SENDER, FIELD_SERIAL_RESPONSE, FIELD_SIGNATURE, Flags,
    TypeMessage, VERSION_PROTOCOL, validate_long_total,
};
use crate::order::OrderBytes;
use crate::output_writer::Writer;
use crate::signature::{MethodSignature, TypeUnique};
use crate::string::{DirectoryPath, StringValue};

/// Position of the `UINT32` with the body length.
const POSITION_LONG_BODY: usize = 4;

/// A message under construction over a preallocated buffer.
#[derive(Debug)]
pub struct WriterMessage<'a> {
    output_writer: Writer<'a>,
    start_body: usize,
}

impl<'a> WriterMessage<'a> {
    /// Writes the header of a message of any type, and leaves the cursor in the body. The signature
    /// of `data_fields` must describe what is written afterwards.
    ///
    /// # Errors
    /// [`ErrorCable::TypeMessageInvalid`], [`ErrorCable::SerialZero`], a missing required field,
    /// an invalid name, or [`ErrorCable::BufferInsufficient`].
    pub fn new(
        buffer_data: &'a mut [u8],
        order: OrderBytes,
        (value_type, option_flags): (TypeMessage, Flags),
        serial: u32,
        data_fields: &DataFields<'_>,
    ) -> Result<Self, ErrorCable> {
        let value_type = check_start(value_type, serial, data_fields)?;
        let mut output_writer = Writer::new(buffer_data, order);
        output_writer.emit_bytes(&[
            order.mark(),
            value_type.byte(),
            option_flags.0,
            VERSION_PROTOCOL,
        ])?;
        output_writer.write_u32(0)?; // length of the body, filled in at the end
        output_writer.write_u32(serial)?;
        let listing = output_writer.open_list(TypeUnique::FIELD_HEADER)?;
        write_fields(&mut output_writer, data_fields)?;
        output_writer.close_list(listing)?;
        output_writer.line_up(Alignment::Eight)?;
        let start_body = output_writer.item_position();
        Ok(Self {
            output_writer,
            start_body,
        })
    }

    /// Starts a method call, which expects a reply.
    ///
    /// # Errors
    /// The same as [`WriterMessage::new`].
    pub fn call_method(
        buffer_data: &'a mut [u8],
        order: OrderBytes,
        serial: u32,
        data_fields: &DataFields<'_>,
    ) -> Result<Self, ErrorCable> {
        let value_type = TypeMessage::CallMethod;
        Self::new(
            buffer_data,
            order,
            (value_type, Flags::default()),
            serial,
            data_fields,
        )
    }

    /// Starts a signal.
    ///
    /// # Errors
    /// The same as [`WriterMessage::new`].
    pub fn event_signal(
        buffer_data: &'a mut [u8],
        order: OrderBytes,
        serial: u32,
        data_fields: &DataFields<'_>,
    ) -> Result<Self, ErrorCable> {
        let value_type = TypeMessage::Signal;
        Self::new(
            buffer_data,
            order,
            (value_type, Flags::default()),
            serial,
            data_fields,
        )
    }

    /// The body writer. Positions keep counting from the start of the message.
    pub fn message_body(&mut self) -> &mut Writer<'a> {
        &mut self.output_writer
    }

    /// Fills in the body length and delivers the message, ready to send.
    ///
    /// # Errors
    /// [`ErrorCable::ContainerWithoutClose`] o [`ErrorCable::MessageTooMuchLong`].
    pub fn complete(mut self) -> Result<&'a [u8], ErrorCable> {
        if self.output_writer.has_containers_open() {
            return Err(ErrorCable::ContainerWithoutClose);
        }
        let long_body = self
            .output_writer
            .item_position()
            .saturating_sub(self.start_body);
        validate_long_total(self.start_body, long_body)?;
        self.output_writer
            .patch_long(POSITION_LONG_BODY, long_body)?;
        Ok(self.output_writer.into_bytes())
    }
}

/// Checks the type, the serials and the fields before anything is written.
fn check_start(
    value_type: TypeMessage,
    serial: u32,
    data_fields: &DataFields<'_>,
) -> Result<TypeMessage, ErrorCable> {
    // The unknown public variant may also contain a known or invalid code.
    let value_type = TypeMessage::from_byte(value_type.byte())?;
    if serial == 0 {
        return Err(ErrorCable::SerialZero);
    }
    if data_fields.serial_response == Some(0) {
        return Err(ErrorCable::SerialResponseZero);
    }
    data_fields.require_mandatory(value_type)?;
    data_fields.validate_names()?;
    Ok(value_type)
}

fn write_fields(
    output_writer: &mut Writer<'_>,
    data_fields: &DataFields<'_>,
) -> Result<(), ErrorCable> {
    write_field_path(output_writer, data_fields.file_path)?;
    write_field_string(output_writer, FIELD_INTERFACE, data_fields.interface)?;
    write_field_string(output_writer, FIELD_MEMBER, data_fields.member)?;
    write_field_string(output_writer, FIELD_NAME_ERROR, data_fields.name_error)?;
    write_field_u32(
        output_writer,
        FIELD_SERIAL_RESPONSE,
        data_fields.serial_response,
    )?;
    write_field_string(output_writer, FIELD_DESTINATION, data_fields.destination)?;
    write_field_string(output_writer, FIELD_SENDER, data_fields.sender)?;
    write_field_signature(output_writer, data_fields.signature_body())?;
    write_field_u32(output_writer, FIELD_DESCRIPTORS, data_fields.descriptors)
}

fn write_field_path(
    output_writer: &mut Writer<'_>,
    file_path: Option<DirectoryPath<'_>>,
) -> Result<(), ErrorCable> {
    file_path.map_or(Ok(()), |file_path| {
        open_field(output_writer, FIELD_PATH, b'o')?;
        output_writer.write_path(file_path)
    })
}

/// Writes the signature of the body; an empty one goes without a field.
fn write_field_signature(
    output_writer: &mut Writer<'_>,
    signature: MethodSignature<'_>,
) -> Result<(), ErrorCable> {
    if signature.is_empties() {
        return Ok(());
    }
    open_field(output_writer, FIELD_SIGNATURE, b'g')?;
    output_writer.write_signature(signature)
}

/// Writes the code and the variant of a field: `(yv)` with a single-code type.
fn open_field(
    output_writer: &mut Writer<'_>,
    source_code: u8,
    value_type: u8,
) -> Result<(), ErrorCable> {
    output_writer.line_up(Alignment::Eight)?;
    output_writer.emit_bytes(&[source_code, 1, value_type, 0])
}

fn write_field_string(
    output_writer: &mut Writer<'_>,
    source_code: u8,
    string: Option<StringValue<'_>>,
) -> Result<(), ErrorCable> {
    string.map_or(Ok(()), |string| {
        open_field(output_writer, source_code, b's')?;
        // The names have already passed their validation, which only admits ASCII without NUL.
        output_writer.write_text_with_long_u32(string.bytes())
    })
}

fn write_field_u32(
    output_writer: &mut Writer<'_>,
    source_code: u8,
    input_value: Option<u32>,
) -> Result<(), ErrorCable> {
    input_value.map_or(Ok(()), |input_value| {
        open_field(output_writer, source_code, b'u')?;
        output_writer.write_u32(input_value)
    })
}

#[cfg(test)]
mod test_suite {
    use super::*;
    use crate::masthead::{LONG_MAXIMUM_MESSAGE, MessageText};

    fn fields_call(signature: &[u8]) -> DataFields<'_> {
        DataFields::call_method(
            Some("org.a11y.atspi.Registry"),
            DirectoryPath::new(b"/org/a11y/atspi/registry").unwrap(),
            "org.a11y.atspi.Registry",
            "RegisterEvent",
            MethodSignature::new(signature).unwrap(),
        )
    }

    #[test]
    fn method_call_body_decodes_in_both_orders() {
        for order in [OrderBytes::Small, OrderBytes::Large] {
            let mut buffer_data = [0xee_u8; 256];
            let data_fields = fields_call(b"sas");
            let mut correspondence =
                WriterMessage::call_method(&mut buffer_data, order, 3, &data_fields).unwrap();
            let message_body = correspondence.message_body();
            message_body
                .write_string("object:state-changed:focused")
                .unwrap();
            let listing = message_body
                .open_list(TypeUnique::new(b"s").unwrap())
                .unwrap();
            message_body.write_string("accessible-name").unwrap();
            message_body.close_list(listing).unwrap();
            let bytes = correspondence.complete().unwrap();

            let fetched_value = MessageText::decode_message(bytes).unwrap();
            let masthead = fetched_value.masthead();
            assert_eq!(masthead.fixed.order, order);
            assert_eq!(masthead.fixed.value_type, TypeMessage::CallMethod);
            assert_eq!(masthead.fixed.serial, 3);
            assert_eq!(masthead.fixed.long_total, bytes.len());
            assert_eq!(
                masthead.data_fields.member.unwrap().bytes(),
                b"RegisterEvent"
            );
            assert_eq!(
                masthead.data_fields.destination.unwrap().bytes(),
                b"org.a11y.atspi.Registry"
            );
            assert_eq!(masthead.data_fields.signature_body().bytes(), b"sas");
            let mut message_body = fetched_value.message_body();
            assert_eq!(
                message_body.read_string().unwrap().bytes(),
                b"object:state-changed:focused"
            );
        }
    }

    #[test]
    fn direct_connection_call_has_no_destination() {
        let data_fields = DataFields::call_method(
            None,
            DirectoryPath::new(b"/a").unwrap(),
            "a.b",
            "C",
            MethodSignature::EMPTIES,
        );
        let mut buffer_data = [0_u8; 128];
        let bytes =
            WriterMessage::call_method(&mut buffer_data, OrderBytes::Small, 1, &data_fields)
                .unwrap()
                .complete()
                .unwrap();
        assert_eq!(
            MessageText::decode_message(bytes)
                .unwrap()
                .masthead()
                .data_fields
                .destination,
            None
        );
    }

    #[test]
    fn signal_has_no_body() {
        let mut buffer_data = [0_u8; 128];
        let data_fields = DataFields::event_signal(
            DirectoryPath::new(b"/a").unwrap(),
            "a.b",
            "C",
            MethodSignature::EMPTIES,
        );
        let bytes =
            WriterMessage::event_signal(&mut buffer_data, OrderBytes::Small, 1, &data_fields)
                .unwrap()
                .complete()
                .unwrap();
        let fetched_value = MessageText::decode_message(bytes).unwrap();
        assert_eq!(
            fetched_value.masthead().fixed.value_type,
            TypeMessage::Signal
        );
        assert_eq!(fetched_value.masthead().fixed.long_body, 0);
        // The empty signature is omitted.
        assert_eq!(fetched_value.masthead().data_fields.signature, None);
    }

    #[test]
    fn header_ends_on_8_byte_boundary() {
        let mut buffer_data = [0_u8; 256];
        let data_fields = fields_call(b"y");
        let correspondence =
            WriterMessage::call_method(&mut buffer_data, OrderBytes::Small, 1, &data_fields)
                .unwrap();
        assert!(
            correspondence
                .output_writer
                .item_position()
                .is_multiple_of(8)
        );
    }

    #[test]
    fn fails_at_every_small_buffer_size_without_crashing() {
        let data_fields = fields_call(b"s");
        let assemble = |buffer_data: &mut [u8]| {
            let mut correspondence =
                WriterMessage::call_method(buffer_data, OrderBytes::Small, 1, &data_fields)?;
            correspondence.message_body().write_string("hola")?;
            correspondence.complete().map(<[u8]>::len)
        };
        let mut wide = [0_u8; 256];
        let length = assemble(&mut wide).unwrap();
        for extent in 0..length {
            let mut small_object = vec![0_u8; extent];
            assert!(
                matches!(
                    assemble(&mut small_object),
                    Err(ErrorCable::BufferInsufficient { .. })
                ),
                "{extent}"
            );
        }
        let mut precise = vec![0_u8; length];
        assert_eq!(assemble(&mut precise), Ok(length));
    }

    #[test]
    fn requires_serial_and_mandatory_fields() {
        let mut buffer_data = [0_u8; 256];
        let data_fields = fields_call(b"");
        assert_eq!(
            WriterMessage::call_method(&mut buffer_data, OrderBytes::Small, 0, &data_fields)
                .unwrap_err(),
            ErrorCable::SerialZero
        );
        let without_path = DataFields {
            file_path: None,
            ..data_fields
        };
        assert_eq!(
            WriterMessage::call_method(&mut buffer_data, OrderBytes::Small, 1, &without_path)
                .unwrap_err(),
            ErrorCable::FieldMissing {
                source_code: FIELD_PATH
            }
        );
        let error = TypeMessage::Error;
        let without_nothing = DataFields::default();
        assert_eq!(
            WriterMessage::new(
                &mut buffer_data,
                OrderBytes::Small,
                (error, Flags::default()),
                1,
                &without_nothing
            )
            .unwrap_err(),
            ErrorCable::FieldMissing {
                source_code: FIELD_NAME_ERROR
            }
        );
    }

    #[test]
    fn does_not_send_invalid_names() {
        let mut buffer_data = [0_u8; 256];
        let file_path = DirectoryPath::new(b"/a").unwrap();
        let malformed_state = [
            (
                DataFields::event_signal(file_path, "sinpuntos", "C", MethodSignature::EMPTIES),
                ErrorCable::InterfaceInvalidates,
            ),
            (
                DataFields::event_signal(file_path, "a.b", "C.D", MethodSignature::EMPTIES),
                ErrorCable::MemberInvalid,
            ),
            (
                DataFields {
                    destination: Some(StringValue::of_text("nodestino")),
                    ..DataFields::event_signal(file_path, "a.b", "C", MethodSignature::EMPTIES)
                },
                ErrorCable::NameBusInvalid,
            ),
            (
                DataFields {
                    sender: Some(StringValue::of_text("a\0.b")),
                    ..DataFields::event_signal(file_path, "a.b", "C", MethodSignature::EMPTIES)
                },
                ErrorCable::NameBusInvalid,
            ),
        ];
        for (data_fields, anticipated) in malformed_state {
            assert_eq!(
                WriterMessage::event_signal(&mut buffer_data, OrderBytes::Small, 1, &data_fields)
                    .unwrap_err(),
                anticipated
            );
        }
    }

    #[test]
    fn does_not_send_zero_response_serial() {
        let mut buffer_data = [0_u8; 256];
        let data_fields = DataFields {
            serial_response: Some(0),
            ..DataFields::default()
        };
        assert_eq!(
            WriterMessage::new(
                &mut buffer_data,
                OrderBytes::Small,
                (TypeMessage::ReturnMethod, Flags::default()),
                1,
                &data_fields
            )
            .unwrap_err(),
            ErrorCable::SerialResponseZero
        );
    }

    #[test]
    fn unknown_type_does_not_bypass_emitted_type_validation() {
        let cases = [
            (0, ErrorCable::TypeMessageInvalid),
            (
                1,
                ErrorCable::FieldMissing {
                    source_code: FIELD_PATH,
                },
            ),
            (
                2,
                ErrorCable::FieldMissing {
                    source_code: FIELD_SERIAL_RESPONSE,
                },
            ),
            (
                3,
                ErrorCable::FieldMissing {
                    source_code: FIELD_NAME_ERROR,
                },
            ),
            (
                4,
                ErrorCable::FieldMissing {
                    source_code: FIELD_PATH,
                },
            ),
        ];
        for (value_type, error) in cases {
            let mut buffer_data = [0_u8; 256];
            assert_eq!(
                WriterMessage::new(
                    &mut buffer_data,
                    OrderBytes::Small,
                    (TypeMessage::Unknown(value_type), Flags::default()),
                    1,
                    &DataFields::default()
                )
                .unwrap_err(),
                error
            );
        }
    }

    #[test]
    fn valid_unknown_type_is_preserved_on_wire() {
        let mut buffer_data = [0_u8; 256];
        let bytes = WriterMessage::new(
            &mut buffer_data,
            OrderBytes::Small,
            (TypeMessage::Unknown(9), Flags::default()),
            1,
            &DataFields::default(),
        )
        .unwrap()
        .complete()
        .unwrap();
        assert_eq!(
            MessageText::decode_message(bytes)
                .unwrap()
                .masthead()
                .fixed
                .value_type,
            TypeMessage::Unknown(9)
        );
    }

    #[test]
    fn does_not_finish_with_open_container() {
        let mut buffer_data = [0_u8; 256];
        let data_fields = fields_call(b"ai");
        let mut correspondence =
            WriterMessage::call_method(&mut buffer_data, OrderBytes::Small, 1, &data_fields)
                .unwrap();
        let _ = correspondence
            .message_body()
            .open_list(TypeUnique::new(b"i").unwrap())
            .unwrap();
        assert_eq!(
            correspondence.complete().unwrap_err(),
            ErrorCable::ContainerWithoutClose
        );
    }

    #[test]
    fn respects_message_length_limit() {
        let mut buffer_data = vec![0_u8; LONG_MAXIMUM_MESSAGE + 4096];
        let data_fields = fields_call(b"ayay");
        let mut correspondence =
            WriterMessage::call_method(&mut buffer_data, OrderBytes::Small, 1, &data_fields)
                .unwrap();
        let element = TypeUnique::new(b"y").unwrap();
        let block_segment = vec![0_u8; crate::LONG_MAXIMUM_LIST];
        for _ in 0..2 {
            let listing = correspondence.message_body().open_list(element).unwrap();
            correspondence
                .message_body()
                .emit_bytes(&block_segment)
                .unwrap();
            correspondence.message_body().close_list(listing).unwrap();
        }
        assert!(matches!(
            correspondence.complete(),
            Err(ErrorCable::MessageTooMuchLong { .. })
        ));
    }

    #[test]
    fn error_reply_includes_message() {
        let mut buffer_data = [0_u8; 256];
        let data_fields = DataFields {
            name_error: Some(StringValue::of_text("org.freedesktop.DBus.Error.Failed")),
            serial_response: Some(9),
            signature: Some(MethodSignature::new(b"s").unwrap()),
            ..DataFields::default()
        };
        let mut correspondence = WriterMessage::new(
            &mut buffer_data,
            OrderBytes::Large,
            (TypeMessage::Error, Flags::WITHOUT_RESPONSE),
            2,
            &data_fields,
        )
        .unwrap();
        correspondence.message_body().write_string("falló").unwrap();
        let bytes = correspondence.complete().unwrap();
        let fetched_value = MessageText::decode_message(bytes).unwrap();
        assert_eq!(
            fetched_value.masthead().data_fields.serial_response,
            Some(9)
        );
        assert_eq!(
            fetched_value
                .message_body()
                .read_string()
                .unwrap()
                .spoken_text(),
            Ok("falló")
        );
    }
}
