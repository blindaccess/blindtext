//! The first 16 bytes of a message: its type, its flags and its lengths.

use super::{LONG_HEADER_FIXED, LONG_MAXIMUM_MESSAGE, VERSION_PROTOCOL};
use crate::alignment::Alignment;
use crate::faults::ErrorCable;
use crate::order::OrderBytes;
use crate::screen_reader::{LONG_MAXIMUM_LIST, Reader};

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
        let (value_type, option_flags) = read_kind(&mut reader)?;
        let long_body = reader.read_long()?;
        let serial = reader.read_u32()?;
        if serial == 0 {
            return Err(ErrorCable::SerialZero);
        }
        let long_fields = read_long_fields(&mut reader)?;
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

/// Reads the order, the type, the flags and the version, which has to be the one we speak.
fn read_kind(reader: &mut Reader<'_>) -> Result<(TypeMessage, Flags), ErrorCable> {
    reader.read_byte()?;
    let value_type = TypeMessage::from_byte(reader.read_byte()?)?;
    let option_flags = Flags(reader.read_byte()?);
    match reader.read_byte()? {
        VERSION_PROTOCOL => Ok((value_type, option_flags)),
        version => Err(ErrorCable::VersionInvalidates { version }),
    }
}

/// Reads the length of the field list, which has the limit of any list.
fn read_long_fields(reader: &mut Reader<'_>) -> Result<usize, ErrorCable> {
    let length = reader.read_long()?;
    if length > LONG_MAXIMUM_LIST {
        return Err(ErrorCable::ListTooMuchLong { length });
    }
    Ok(length)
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
