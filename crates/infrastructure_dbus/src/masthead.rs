//! Decode header fields and their extensions without reading the body.
//! Socket input validates names before dispatch.

use crate::alignment::Alignment;
use crate::faults::ErrorCable;
use crate::input_value::Values;
use crate::names::{validate_interface, validate_member, validate_name_bus, validate_name_error};
use crate::order::OrderBytes;
use crate::screen_reader::{LONG_MAXIMUM_LIST, Reader};
use crate::signature::{MethodSignature, TypeUnique};
use crate::string::{DirectoryPath, StringValue};
use crate::validation::DescriptorRange;

/// Limit of a complete message, in bytes.
pub const LONG_MAXIMUM_MESSAGE: usize = 1 << 27;
/// Bytes needed to know how large the message is.
pub const LONG_HEADER_FIXED: usize = 16;
/// Major version of the protocol.
pub const VERSION_PROTOCOL: u8 = 1;

/// Position of the `UINT32` with the length of the field list.
pub(crate) const POSITION_LONG_FIELDS: usize = 12;

// Codes of the header fields.
const FIELD_INVALID: u8 = 0;
pub(crate) const FIELD_PATH: u8 = 1;
pub(crate) const FIELD_INTERFACE: u8 = 2;
pub(crate) const FIELD_MEMBER: u8 = 3;
pub(crate) const FIELD_NAME_ERROR: u8 = 4;
pub(crate) const FIELD_SERIAL_RESPONSE: u8 = 5;
pub(crate) const FIELD_DESTINATION: u8 = 6;
pub(crate) const FIELD_SENDER: u8 = 7;
pub(crate) const FIELD_SIGNATURE: u8 = 8;
pub(crate) const FIELD_DESCRIPTORS: u8 = 9;

/// Message type. An unknown one is ignored, but it must be well formed.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum TypeMessage {
    CallMethod,
    ReturnMethod,
    Error,
    Signal,
    Unknown(u8),
}

impl TypeMessage {
    /// Interprets the second byte of the message.
    ///
    /// # Errors
    /// [`ErrorCable::TypeMessageInvalid`] si es 0.
    pub const fn from_byte(byte: u8) -> Result<Self, ErrorCable> {
        match byte {
            0 => Err(ErrorCable::TypeMessageInvalid),
            1 => Ok(Self::CallMethod),
            2 => Ok(Self::ReturnMethod),
            3 => Ok(Self::Error),
            4 => Ok(Self::Signal),
            other_item => Ok(Self::Unknown(other_item)),
        }
    }

    /// The byte that represents this type on the wire.
    #[must_use]
    pub const fn byte(self) -> u8 {
        match self {
            Self::CallMethod => 1,
            Self::ReturnMethod => 2,
            Self::Error => 3,
            Self::Signal => 4,
            Self::Unknown(other_item) => other_item,
        }
    }
}

/// Message flags. Unknown ones are kept and ignored.
#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub struct Flags(pub u8);

impl Flags {
    /// `NO_REPLY_EXPECTED`.
    pub const WITHOUT_RESPONSE: Self = Self(0x1);
    /// `NO_AUTO_START`.
    pub const WITHOUT_STARTUP: Self = Self(0x2);
    /// `ALLOW_INTERACTIVE_AUTHORIZATION`.
    pub const AUTHORIZATION_INTERACTIVE: Self = Self(0x4);

    /// `true` if all the flags in `other_items` are set.
    #[must_use]
    pub const fn includes(self, other_items: Self) -> bool {
        self.0 & other_items.0 == other_items.0
    }
}

/// The first 16 bytes of the message, with the lengths already checked against the limits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeaderFixed {
    pub order: OrderBytes,
    pub value_type: TypeMessage,
    pub option_flags: Flags,
    pub long_body: usize,
    pub serial: u32,
    /// Where the body starts, counted from the start of the message.
    pub start_body: usize,
    /// How large the whole message is.
    pub long_total: usize,
}

impl HeaderFixed {
    /// Reads and checks the fixed part. 16 bytes is enough, and that is enough to know how many
    /// more are needed.
    ///
    /// # Errors
    /// [`ErrorCable::MessageIncomplete`] with fewer than 16 bytes, or the violated rule.
    pub fn read_from(project_data: &[u8]) -> Result<Self, ErrorCable> {
        let fixed = project_data
            .get(..LONG_HEADER_FIXED)
            .ok_or(ErrorCable::MessageIncomplete {
                necessary: LONG_HEADER_FIXED,
                available_item: project_data.len(),
            })?;
        let mut reader = Reader::of_message(fixed)?;
        reader.read_byte()?;
        let value_type = TypeMessage::from_byte(reader.read_byte()?)?;
        let option_flags = Flags(reader.read_byte()?);
        let version = reader.read_byte()?;
        if version != VERSION_PROTOCOL {
            return Err(ErrorCable::VersionInvalidates { version });
        }
        let long_body = reader.read_long()?;
        let serial = reader.read_u32()?;
        if serial == 0 {
            return Err(ErrorCable::SerialZero);
        }
        let long_fields = reader.read_long()?;
        if long_fields > LONG_MAXIMUM_LIST {
            return Err(ErrorCable::ListTooMuchLong {
                length: long_fields,
            });
        }
        let start_body = calculate_start_body(long_fields)?;
        let long_total = validate_long_total(start_body, long_body)?;
        Ok(Self {
            order: reader.order(),
            value_type,
            option_flags,
            long_body,
            serial,
            start_body,
            long_total,
        })
    }
}

/// The header ends at a boundary of 8, after the padding of the fields.
pub(crate) fn calculate_start_body(long_fields: usize) -> Result<usize, ErrorCable> {
    LONG_HEADER_FIXED
        .checked_add(long_fields)
        .and_then(|end_point| end_point.checked_add(Alignment::Eight.padding(end_point)))
        .ok_or(ErrorCable::MessageTooMuchLong { length: usize::MAX })
}

/// Adds the header and the body, and checks the message limit.
pub(crate) fn validate_long_total(
    start_body: usize,
    long_body: usize,
) -> Result<usize, ErrorCable> {
    let length = start_body
        .checked_add(long_body)
        .ok_or(ErrorCable::MessageTooMuchLong { length: usize::MAX })?;
    if length > LONG_MAXIMUM_MESSAGE {
        return Err(ErrorCable::MessageTooMuchLong { length });
    }
    Ok(length)
}

/// The header fields. They serve equally for reading and for building a message.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DataFields<'a> {
    pub file_path: Option<DirectoryPath<'a>>,
    pub interface: Option<StringValue<'a>>,
    pub member: Option<StringValue<'a>>,
    pub name_error: Option<StringValue<'a>>,
    pub serial_response: Option<u32>,
    pub destination: Option<StringValue<'a>>,
    pub sender: Option<StringValue<'a>>,
    pub signature: Option<MethodSignature<'a>>,
    pub descriptors: Option<u32>,
}

impl<'a> DataFields<'a> {
    /// Fields of a method call. A direct connection carries no destination.
    #[must_use]
    pub fn call_method(
        destination: Option<&'a str>,
        file_path: DirectoryPath<'a>,
        interface: &'a str,
        member: &'a str,
        signature: MethodSignature<'a>,
    ) -> Self {
        Self {
            file_path: Some(file_path),
            interface: Some(StringValue::of_text(interface)),
            member: Some(StringValue::of_text(member)),
            destination: destination.map(StringValue::of_text),
            signature: Some(signature),
            ..Self::default()
        }
    }

    /// Fields of a signal.
    #[must_use]
    pub fn event_signal(
        file_path: DirectoryPath<'a>,
        interface: &'a str,
        member: &'a str,
        signature: MethodSignature<'a>,
    ) -> Self {
        Self {
            file_path: Some(file_path),
            interface: Some(StringValue::of_text(interface)),
            member: Some(StringValue::of_text(member)),
            signature: Some(signature),
            ..Self::default()
        }
    }

    /// Body signature. If the field is missing, it is the empty one.
    #[must_use]
    pub fn signature_body(&self) -> MethodSignature<'a> {
        self.signature.unwrap_or(MethodSignature::EMPTIES)
    }

    /// Number of descriptors that accompany the message. If the field is missing, it is zero.
    #[must_use]
    pub fn amount_descriptors(&self) -> u32 {
        self.descriptors.unwrap_or(0)
    }

    /// Check all supplied header names before routing a message.
    ///
    /// # Errors
    /// The error of the first invalid name.
    pub fn validate_names(&self) -> Result<(), ErrorCable> {
        inspect_state(self.interface, validate_interface)?;
        inspect_state(self.member, validate_member)?;
        inspect_state(self.name_error, validate_name_error)?;
        inspect_state(self.destination, validate_name_bus)?;
        inspect_state(self.sender, validate_name_bus)
    }

    /// Checks that the fields the message type requires are present.
    pub(crate) fn require_mandatory(&self, value_type: TypeMessage) -> Result<(), ErrorCable> {
        let require = |is_present: bool, source_code| {
            is_present
                .then_some(())
                .ok_or(ErrorCable::FieldMissing { source_code })
        };
        match value_type {
            TypeMessage::CallMethod => {
                require(self.file_path.is_some(), FIELD_PATH)?;
                require(self.member.is_some(), FIELD_MEMBER)
            }
            TypeMessage::Signal => {
                require(self.file_path.is_some(), FIELD_PATH)?;
                require(self.interface.is_some(), FIELD_INTERFACE)?;
                require(self.member.is_some(), FIELD_MEMBER)
            }
            TypeMessage::Error => {
                require(self.name_error.is_some(), FIELD_NAME_ERROR)?;
                require(self.serial_response.is_some(), FIELD_SERIAL_RESPONSE)
            }
            TypeMessage::ReturnMethod => {
                require(self.serial_response.is_some(), FIELD_SERIAL_RESPONSE)
            }
            TypeMessage::Unknown(_) => Ok(()),
        }
    }

    /// Reads the field list with a cursor bounded to it.
    fn read_from(mut reader: Reader<'a>) -> Result<Self, ErrorCable> {
        let mut data_fields = Self::default();
        let mut indices = DescriptorRange::default();
        while reader.remaining() != 0 {
            reader.line_up(Alignment::Eight)?;
            let source_code = reader.read_byte()?;
            // Inside the `(yv)` struct and its variant.
            let mut input_value = reader.inside()?.inside()?;
            let value_type = input_value.read_type_unique()?;
            data_fields.read_field(source_code, value_type, &mut input_value, &mut indices)?;
            reader.reach(&input_value);
        }
        indices.check(data_fields.amount_descriptors())?;
        Ok(data_fields)
    }

    fn read_field(
        &mut self,
        source_code: u8,
        value_type: TypeUnique<'a>,
        input_value: &mut Reader<'a>,
        indices: &mut DescriptorRange,
    ) -> Result<(), ErrorCable> {
        let type_required = |anticipated| require_type(source_code, value_type, anticipated);
        match source_code {
            FIELD_INVALID => Err(ErrorCable::FieldInvalid),
            FIELD_PATH => {
                type_required(b'o')?;
                set_item(&mut self.file_path, source_code, input_value.read_path()?)
            }
            FIELD_INTERFACE => {
                read_string(&mut self.interface, source_code, value_type, input_value)
            }
            FIELD_MEMBER => read_string(&mut self.member, source_code, value_type, input_value),
            FIELD_NAME_ERROR => {
                read_string(&mut self.name_error, source_code, value_type, input_value)
            }
            FIELD_DESTINATION => {
                read_string(&mut self.destination, source_code, value_type, input_value)
            }
            FIELD_SENDER => read_string(&mut self.sender, source_code, value_type, input_value),
            FIELD_SERIAL_RESPONSE => {
                type_required(b'u')?;
                let serial = input_value.read_u32()?;
                if serial == 0 {
                    return Err(ErrorCable::SerialResponseZero);
                }
                set_item(&mut self.serial_response, source_code, serial)
            }
            FIELD_SIGNATURE => {
                type_required(b'g')?;
                set_item(
                    &mut self.signature,
                    source_code,
                    input_value.read_signature()?,
                )
            }
            FIELD_DESCRIPTORS => {
                type_required(b'u')?;
                set_item(&mut self.descriptors, source_code, input_value.read_u32()?)
            }
            // Check extension values even when their fields are ignored.
            _ => input_value.validate_value(value_type, indices),
        }
    }
}

fn inspect_state(
    object_name: Option<StringValue<'_>>,
    validate_value: fn(&[u8]) -> Result<(), ErrorCable>,
) -> Result<(), ErrorCable> {
    object_name.map_or(Ok(()), |object_name| validate_value(object_name.bytes()))
}

fn read_string<'a>(
    data_field: &mut Option<StringValue<'a>>,
    source_code: u8,
    value_type: TypeUnique<'a>,
    input_value: &mut Reader<'a>,
) -> Result<(), ErrorCable> {
    require_type(source_code, value_type, b's')?;
    set_item(data_field, source_code, input_value.read_string()?)
}

fn require_type(
    source_code: u8,
    value_type: TypeUnique<'_>,
    anticipated: u8,
) -> Result<(), ErrorCable> {
    if value_type.bytes() == [anticipated] {
        Ok(())
    } else {
        Err(ErrorCable::FieldWithTypeInvalid {
            source_code,
            value_type: value_type.source_code(),
        })
    }
}

/// A filter and a consumer can never read different values from the same message.
fn set_item<T>(
    data_field: &mut Option<T>,
    source_code: u8,
    input_value: T,
) -> Result<(), ErrorCable> {
    if data_field.is_some() {
        return Err(ErrorCable::FieldRepeated { source_code });
    }
    *data_field = Some(input_value);
    Ok(())
}

/// The complete header. It comes out of the buffer without touching the body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header<'a> {
    pub fixed: HeaderFixed,
    pub data_fields: DataFields<'a>,
}

impl<'a> Header<'a> {
    /// Reads the header. `project_data` must start at the first byte of the message, and it is enough for
    /// it to reach the start of the body.
    ///
    /// # Errors
    /// [`ErrorCable::MessageIncomplete`], or any violation of the header format.
    pub fn decode_message(project_data: &'a [u8]) -> Result<Self, ErrorCable> {
        let fixed = HeaderFixed::read_from(project_data)?;
        let block_segment =
            project_data
                .get(..fixed.start_body)
                .ok_or(ErrorCable::MessageIncomplete {
                    necessary: fixed.start_body,
                    available_item: project_data.len(),
                })?;
        let mut reader = Reader::new(block_segment, fixed.order);
        reader.record(POSITION_LONG_FIELDS)?;
        let data_fields = DataFields::read_from(reader.enter_list(TypeUnique::FIELD_HEADER)?)?;
        reader.line_up(Alignment::Eight)?;
        data_fields.require_mandatory(fixed.value_type)?;
        if fixed.long_body != 0 && data_fields.signature_body().is_empties() {
            return Err(ErrorCable::BodyWithoutSignature {
                length: fixed.long_body,
            });
        }
        Ok(Self { fixed, data_fields })
    }
}

/// A whole message over the input buffer.
#[derive(Clone, Copy, Debug)]
pub struct MessageText<'a> {
    masthead: Header<'a>,
    project_data: &'a [u8],
}

impl<'a> MessageText<'a> {
    /// Takes the first message of `project_data`. What follows in the buffer belongs to the next message:
    /// [`HeaderFixed::long_total`] says where it starts.
    ///
    /// # Errors
    /// [`ErrorCable::MessageIncomplete`], or any violation of the header format.
    pub fn decode_message(project_data: &'a [u8]) -> Result<Self, ErrorCable> {
        let masthead = Header::decode_message(project_data)?;
        let necessary = masthead.fixed.long_total;
        let project_data = project_data
            .get(..necessary)
            .ok_or(ErrorCable::MessageIncomplete {
                necessary,
                available_item: project_data.len(),
            })?;
        Ok(Self {
            masthead,
            project_data,
        })
    }

    /// The header, already decoded.
    #[must_use]
    pub fn masthead(&self) -> &Header<'a> {
        &self.masthead
    }

    /// The bytes of the message, from beginning to end.
    #[must_use]
    pub fn bytes(&self) -> &'a [u8] {
        self.project_data
    }

    /// Cursor at the start of the body, to read with types known in advance.
    #[must_use]
    pub fn message_body(&self) -> Reader<'a> {
        let mut reader = Reader::new(self.project_data, self.masthead.fixed.order);
        // The length was checked when decoding, so `start_body` always fits.
        let _ = reader.record(self.masthead.fixed.start_body);
        reader
    }

    /// Walks the body, guided by its signature.
    #[must_use]
    pub fn input_values(&self) -> Values<'a> {
        Values::of_block(
            self.message_body(),
            self.masthead.data_fields.signature_body(),
        )
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;
    use crate::input_value::Amount;

    /// Adds a `(yv)` field with a value of 4-byte alignment, in little-endian order.
    fn data_field(
        output_result: &mut Vec<u8>,
        source_code: u8,
        value_type: u8,
        input_value: &[u8],
    ) {
        while !output_result.len().is_multiple_of(8) {
            output_result.push(0);
        }
        output_result.extend_from_slice(&[source_code, 1, value_type, 0]);
        output_result.extend_from_slice(input_value);
    }

    fn spoken_text(contents_value: &str) -> Vec<u8> {
        let mut bytes = u32::try_from(contents_value.len())
            .unwrap()
            .to_le_bytes()
            .to_vec();
        bytes.extend_from_slice(contents_value.as_bytes());
        bytes.push(0);
        bytes
    }

    fn signature(contents_value: &str) -> Vec<u8> {
        let mut bytes = vec![u8::try_from(contents_value.len()).unwrap()];
        bytes.extend_from_slice(contents_value.as_bytes());
        bytes.push(0);
        bytes
    }

    /// Builds a message in little-endian order from an already built list of fields.
    fn correspondence(value_type: u8, data_fields: &[u8], message_body: &[u8]) -> Vec<u8> {
        let mut output_result = vec![b'l', value_type, 0, 1];
        output_result.extend_from_slice(&u32::try_from(message_body.len()).unwrap().to_le_bytes());
        output_result.extend_from_slice(&7_u32.to_le_bytes());
        output_result.extend_from_slice(&u32::try_from(data_fields.len()).unwrap().to_le_bytes());
        output_result.extend_from_slice(data_fields);
        while !output_result.len().is_multiple_of(8) {
            output_result.push(0);
        }
        output_result.extend_from_slice(message_body);
        output_result
    }

    /// Fields of a valid signal, with the three required ones.
    fn fields_of_signal() -> Vec<u8> {
        let mut data_fields = vec![0_u8; 16];
        data_field(&mut data_fields, FIELD_PATH, b'o', &spoken_text("/a"));
        data_field(&mut data_fields, FIELD_INTERFACE, b's', &spoken_text("a.b"));
        data_field(&mut data_fields, FIELD_MEMBER, b's', &spoken_text("C"));
        data_fields.split_off(16)
    }

    #[test]
    fn reads_signal_with_its_fields() {
        let project_data = correspondence(4, &fields_of_signal(), &[]);
        let fetched_value = MessageText::decode_message(&project_data).unwrap();
        let masthead = fetched_value.masthead();
        assert_eq!(masthead.fixed.value_type, TypeMessage::Signal);
        assert_eq!(masthead.fixed.serial, 7);
        assert_eq!(masthead.fixed.order, OrderBytes::Small);
        assert_eq!(masthead.data_fields.file_path.unwrap().spoken_text(), "/a");
        assert_eq!(masthead.data_fields.interface.unwrap().bytes(), b"a.b");
        assert_eq!(masthead.data_fields.member.unwrap().spoken_text(), Ok("C"));
        assert_eq!(masthead.data_fields.sender, None);
        assert!(masthead.data_fields.signature_body().is_empties());
        assert_eq!(masthead.data_fields.amount_descriptors(), 0);
        assert_eq!(masthead.fixed.long_total, project_data.len());
    }

    #[test]
    fn reads_all_fields() {
        let mut data_fields = vec![0_u8; 16];
        data_field(&mut data_fields, FIELD_PATH, b'o', &spoken_text("/a"));
        data_field(&mut data_fields, FIELD_INTERFACE, b's', &spoken_text("a.b"));
        data_field(&mut data_fields, FIELD_MEMBER, b's', &spoken_text("C"));
        data_field(
            &mut data_fields,
            FIELD_NAME_ERROR,
            b's',
            &spoken_text("e.f"),
        );
        data_field(
            &mut data_fields,
            FIELD_SERIAL_RESPONSE,
            b'u',
            &3_u32.to_le_bytes(),
        );
        data_field(
            &mut data_fields,
            FIELD_DESTINATION,
            b's',
            &spoken_text(":1.2"),
        );
        data_field(&mut data_fields, FIELD_SENDER, b's', &spoken_text(":1.3"));
        data_field(&mut data_fields, FIELD_SIGNATURE, b'g', &signature("u"));
        data_field(
            &mut data_fields,
            FIELD_DESCRIPTORS,
            b'u',
            &2_u32.to_le_bytes(),
        );
        let project_data = correspondence(1, &data_fields.split_off(16), &9_u32.to_le_bytes());
        let fetched_value = MessageText::decode_message(&project_data).unwrap();
        let data_fields = fetched_value.masthead().data_fields;
        assert_eq!(data_fields.file_path.unwrap().spoken_text(), "/a");
        assert_eq!(data_fields.name_error.unwrap().bytes(), b"e.f");
        assert_eq!(data_fields.serial_response, Some(3));
        assert_eq!(data_fields.destination.unwrap().bytes(), b":1.2");
        assert_eq!(data_fields.sender.unwrap().bytes(), b":1.3");
        assert_eq!(data_fields.signature_body().bytes(), b"u");
        assert_eq!(data_fields.amount_descriptors(), 2);
        assert!(data_fields.validate_names().is_ok());
        let mut message_body = fetched_value.message_body();
        assert_eq!(message_body.read_u32(), Ok(9));
        let mut input_values = fetched_value.input_values();
        assert!(matches!(input_values.next(), Some(Ok(Amount::U32(9)))));
        assert!(input_values.next().is_none());
    }

    #[test]
    fn signature_field_is_unaligned_and_header_pads_to_eight() {
        let mut data_fields = vec![0_u8; 16];
        data_field(&mut data_fields, FIELD_PATH, b'o', &spoken_text("/a"));
        data_field(&mut data_fields, FIELD_MEMBER, b's', &spoken_text("C"));
        data_field(&mut data_fields, FIELD_SIGNATURE, b'g', &signature("yy"));
        let project_data = correspondence(1, &data_fields.split_off(16), &[1, 2]);
        let fetched_value = MessageText::decode_message(&project_data).unwrap();
        assert!(fetched_value.masthead().fixed.start_body.is_multiple_of(8));
        assert_eq!(fetched_value.message_body().read_byte(), Ok(1));
    }

    #[test]
    fn does_not_read_body_when_parsing_header() {
        let mut data_fields = vec![0_u8; 16];
        data_field(&mut data_fields, FIELD_PATH, b'o', &spoken_text("/a"));
        data_field(&mut data_fields, FIELD_MEMBER, b's', &spoken_text("C"));
        data_field(&mut data_fields, FIELD_SIGNATURE, b'g', &signature("s"));
        let project_data = correspondence(1, &data_fields.split_off(16), &[0xff; 32]);
        let fetched_value = MessageText::decode_message(&project_data).unwrap();
        assert!(fetched_value.message_body().read_string().is_err());
    }

    #[test]
    fn accepts_data_through_body_start() {
        let mut data_fields = vec![0_u8; 16];
        data_field(&mut data_fields, FIELD_PATH, b'o', &spoken_text("/a"));
        data_field(&mut data_fields, FIELD_MEMBER, b's', &spoken_text("C"));
        data_field(&mut data_fields, FIELD_SIGNATURE, b'g', &signature("ay"));
        let project_data = correspondence(1, &data_fields.split_off(16), &[0; 64]);
        let startup_state = HeaderFixed::read_from(&project_data).unwrap().start_body;
        assert!(Header::decode_message(&project_data[..startup_state]).is_ok());
        assert!(matches!(
            Header::decode_message(&project_data[..startup_state - 1]),
            Err(ErrorCable::MessageIncomplete { .. })
        ));
        assert!(matches!(
            MessageText::decode_message(&project_data[..startup_state]),
            Err(ErrorCable::MessageIncomplete { .. })
        ));
    }

    #[test]
    fn remaining_buffer_bytes_belong_to_next_message() {
        let mut project_data = correspondence(4, &fields_of_signal(), &[]);
        let length = project_data.len();
        project_data.extend_from_slice(b"siguiente");
        let fetched_value = MessageText::decode_message(&project_data).unwrap();
        assert_eq!(fetched_value.bytes().len(), length);
    }

    #[test]
    fn reports_remaining_amount_using_only_16_bytes() {
        let project_data = correspondence(4, &fields_of_signal(), &[]);
        assert_eq!(
            HeaderFixed::read_from(&project_data[..16])
                .unwrap()
                .long_total,
            project_data.len()
        );
        assert_eq!(
            HeaderFixed::read_from(&project_data[..15]),
            Err(ErrorCable::MessageIncomplete {
                necessary: 16,
                available_item: 15
            })
        );
    }

    /// Applies `change_event` to a valid message and decodes it.
    fn with_change(change_event: impl FnOnce(&mut Vec<u8>)) -> Result<(), ErrorCable> {
        let mut project_data = correspondence(4, &fields_of_signal(), &[]);
        change_event(&mut project_data);
        MessageText::decode_message(&project_data).map(|_| ())
    }

    #[test]
    fn rejects_invalid_fixed_part() {
        assert_eq!(
            with_change(|d| d[0] = b'x'),
            Err(ErrorCable::MarkOrderInvalidates { mark: b'x' })
        );
        assert_eq!(
            with_change(|d| d[1] = 0),
            Err(ErrorCable::TypeMessageInvalid)
        );
        assert_eq!(
            with_change(|d| d[3] = 2),
            Err(ErrorCable::VersionInvalidates { version: 2 })
        );
        assert_eq!(
            with_change(|d| d[8..12].fill(0)),
            Err(ErrorCable::SerialZero)
        );
    }

    #[test]
    fn rejects_oversized_lengths_without_overflow() {
        let with_long = |message_body: u32, data_fields: u32| {
            let mut project_data = vec![b'l', 4, 0, 1];
            project_data.extend_from_slice(&message_body.to_le_bytes());
            project_data.extend_from_slice(&1_u32.to_le_bytes());
            project_data.extend_from_slice(&data_fields.to_le_bytes());
            HeaderFixed::read_from(&project_data)
        };
        assert!(matches!(
            with_long(u32::MAX, 0),
            Err(ErrorCable::MessageTooMuchLong { .. })
        ));
        assert!(matches!(
            with_long(0, u32::MAX),
            Err(ErrorCable::ListTooMuchLong { .. })
        ));
        let limit = u32::try_from(LONG_MAXIMUM_MESSAGE).unwrap();
        assert!(with_long(limit - 16, 0).is_ok());
        assert_eq!(
            with_long(limit - 15, 0),
            Err(ErrorCable::MessageTooMuchLong {
                length: LONG_MAXIMUM_MESSAGE + 1
            })
        );
    }

    #[test]
    fn requires_each_type_mandatory_fields() {
        let mut only_path = vec![0_u8; 16];
        data_field(&mut only_path, FIELD_PATH, b'o', &spoken_text("/a"));
        let only_path = only_path.split_off(16);
        let read_from = |value_type| {
            MessageText::decode_message(&correspondence(value_type, &only_path, &[])).map(|_| ())
        };
        assert_eq!(
            read_from(1),
            Err(ErrorCable::FieldMissing { source_code: 3 })
        );
        assert_eq!(
            read_from(4),
            Err(ErrorCable::FieldMissing { source_code: 2 })
        );
        assert_eq!(
            read_from(2),
            Err(ErrorCable::FieldMissing { source_code: 5 })
        );
        assert_eq!(
            read_from(3),
            Err(ErrorCable::FieldMissing { source_code: 4 })
        );
    }

    #[test]
    fn unknown_message_type_passes_when_well_formed() {
        let project_data = correspondence(9, &[], &[]);
        let fetched_value = MessageText::decode_message(&project_data).unwrap();
        assert_eq!(
            fetched_value.masthead().fixed.value_type,
            TypeMessage::Unknown(9)
        );
    }

    // Validate the complete body even if the consumer ignores a field.
    #[test]
    fn validates_nested_input() {
        let validate_input = |signature_body: &str, bytes: &[u8]| {
            let mut fields = Vec::new();
            data_field(
                &mut fields,
                FIELD_SIGNATURE,
                b'g',
                &signature(signature_body),
            );
            let frame = correspondence(9, &fields, bytes);
            MessageText::decode_message(&frame)?.validate_input()
        };
        let mut bytes = [
            16, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, b'x', 0, 1, b'b', 0, 0, 0, 0, 1, 0, 0, 0,
        ];
        assert_eq!(validate_input("a{sv}", &bytes), Ok(()));
        bytes[20] = 2;
        assert_eq!(
            validate_input("a{sv}", &bytes),
            Err(ErrorCable::BooleanInvalid { input_value: 2 })
        );
        bytes[12] = 0xff;
        assert!(matches!(
            validate_input("a{sv}", &bytes),
            Err(ErrorCable::Utf8Invalid { .. })
        ));
        assert_eq!(
            validate_input("y", &[1, 2]),
            Err(ErrorCable::DataLeftovers {
                remaining_excess: 1
            })
        );
        assert!(validate_input("ah", &[4, 0, 0, 0, 0, 0, 0, 0]).is_err());
        assert!(validate_input("au", &[1, 0, 0, 0, 1]).is_err());
    }

    // An extension can refer to descriptors declared later in the header.
    #[test]
    fn validates_extension_descriptors() {
        let mut fields = Vec::new();
        data_field(&mut fields, 200, b'h', &1_u32.to_le_bytes());
        data_field(&mut fields, FIELD_DESCRIPTORS, b'u', &2_u32.to_le_bytes());
        assert!(MessageText::decode_message(&correspondence(9, &fields, &[])).is_ok());
        fields[4] = 2;
        assert!(matches!(
            MessageText::decode_message(&correspondence(9, &fields, &[])),
            Err(ErrorCable::InvalidDescriptorIndex {
                index: 2,
                descriptors: 2
            })
        ));
    }

    #[test]
    fn ignores_unknown_field_and_requires_well_formed_payload() {
        let mut data_fields = vec![0_u8; 16];
        data_field(&mut data_fields, 200, b's', &spoken_text("nuevo"));
        let project_data = correspondence(9, &data_fields.split_off(16), &[]);
        assert!(MessageText::decode_message(&project_data).is_ok());

        let mut data_fields = vec![0_u8; 16];
        data_field(&mut data_fields, 200, b's', &[0xff, 0xff, 0xff, 0x7f, 0]);
        let project_data = correspondence(9, &data_fields.split_off(16), &[]);
        assert!(matches!(
            MessageText::decode_message(&project_data),
            Err(ErrorCable::OutsideOfRange { .. })
        ));
    }

    #[test]
    fn rejects_zero_field() {
        let mut data_fields = vec![0_u8; 16];
        data_field(&mut data_fields, FIELD_INVALID, b's', &spoken_text("x"));
        let project_data = correspondence(9, &data_fields.split_off(16), &[]);
        assert_eq!(
            MessageText::decode_message(&project_data).unwrap_err(),
            ErrorCable::FieldInvalid
        );
    }

    #[test]
    fn rejects_known_field_with_wrong_type() {
        let mut data_fields = vec![0_u8; 16];
        data_field(
            &mut data_fields,
            FIELD_INTERFACE,
            b'u',
            &1_u32.to_le_bytes(),
        );
        let project_data = correspondence(9, &data_fields.split_off(16), &[]);
        assert_eq!(
            MessageText::decode_message(&project_data).unwrap_err(),
            ErrorCable::FieldWithTypeInvalid {
                source_code: FIELD_INTERFACE,
                value_type: b'u'
            }
        );
    }

    #[test]
    fn rejects_duplicate_field() {
        let mut data_fields = vec![0_u8; 16];
        data_field(&mut data_fields, FIELD_INTERFACE, b's', &spoken_text("a.b"));
        data_field(&mut data_fields, FIELD_INTERFACE, b's', &spoken_text("c.d"));
        let project_data = correspondence(9, &data_fields.split_off(16), &[]);
        assert_eq!(
            MessageText::decode_message(&project_data).unwrap_err(),
            ErrorCable::FieldRepeated {
                source_code: FIELD_INTERFACE
            }
        );
    }

    #[test]
    fn rejects_zero_response_serial() {
        let mut data_fields = vec![0_u8; 16];
        data_field(
            &mut data_fields,
            FIELD_SERIAL_RESPONSE,
            b'u',
            &0_u32.to_le_bytes(),
        );
        let project_data = correspondence(2, &data_fields.split_off(16), &[]);
        assert_eq!(
            MessageText::decode_message(&project_data).unwrap_err(),
            ErrorCable::SerialResponseZero
        );
    }

    #[test]
    fn rejects_body_without_signature() {
        let project_data = correspondence(4, &fields_of_signal(), &[1]);
        assert_eq!(
            MessageText::decode_message(&project_data).unwrap_err(),
            ErrorCable::BodyWithoutSignature { length: 1 }
        );
    }

    #[test]
    fn rejects_garbage_in_header_padding() {
        let mut data_fields = vec![0_u8; 16];
        data_field(&mut data_fields, FIELD_SIGNATURE, b'g', &signature("y"));
        let mut project_data = correspondence(9, &data_fields.split_off(16), &[]);
        // The fields end at position 23, and byte 23 is padding.
        assert_eq!(project_data.len(), 24);
        project_data[23] = 1;
        assert_eq!(
            MessageText::decode_message(&project_data).unwrap_err(),
            ErrorCable::PaddingNoNull { item_position: 23 }
        );
    }

    #[test]
    fn rejects_invalid_path_in_header() {
        let mut data_fields = vec![0_u8; 16];
        data_field(&mut data_fields, FIELD_PATH, b'o', &spoken_text("no/ruta"));
        let project_data = correspondence(9, &data_fields.split_off(16), &[]);
        assert_eq!(
            MessageText::decode_message(&project_data).unwrap_err(),
            ErrorCable::PathInvalidates
        );
    }

    #[test]
    fn names_are_validated_only_on_request() {
        let mut data_fields = vec![0_u8; 16];
        data_field(
            &mut data_fields,
            FIELD_INTERFACE,
            b's',
            &spoken_text("sinpuntos"),
        );
        let project_data = correspondence(9, &data_fields.split_off(16), &[]);
        let fetched_value = MessageText::decode_message(&project_data).unwrap();
        assert_eq!(
            fetched_value.masthead().data_fields.validate_names(),
            Err(ErrorCable::InterfaceInvalidates)
        );
    }

    #[test]
    fn maps_types_and_flags() {
        for byte in 1..=255 {
            assert_eq!(TypeMessage::from_byte(byte).unwrap().byte(), byte);
        }
        let option_flags = Flags(0x1 | 0x4 | 0x80);
        assert!(option_flags.includes(Flags::WITHOUT_RESPONSE));
        assert!(option_flags.includes(Flags::AUTHORIZATION_INTERACTIVE));
        assert!(!option_flags.includes(Flags::WITHOUT_STARTUP));
    }
}
