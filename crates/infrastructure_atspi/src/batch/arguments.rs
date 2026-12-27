//! Encodes the arguments of the batch queries.

use infrastructure_dbus::{ErrorCable, Writer};

use super::{ArgumentsCollection, ArgumentsGeometry};
use crate::event_list::PROPERTIES_REQUESTED;
use crate::registration_events::{SIGNATURE_REGISTER_EVENT, write_register_event};

/// Typed arguments of a batch call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArgumentsBatch<'a> {
    NothingSelected,
    AText(&'a str),
    TwoTexts(&'a str, &'a str),
    /// Accessibility event and the common properties requested from the registry.
    RegisterEvent(&'a str),
    /// A signed and an unsigned integer, like `Text.GetStringAtOffset(offset, granularidad)`.
    TwoIntegers(i32, u32),
    RangeText(i32, i32),
    Integer(i32),
    DisplacementWithDefaults(i32),
    Geometry(ArgumentsGeometry),
    Collection(ArgumentsCollection<'a>),
}

impl ArgumentsBatch<'_> {
    /// Signature of the call body.
    #[must_use]
    pub const fn signature(&self) -> &'static [u8] {
        match self {
            Self::NothingSelected => b"",
            Self::AText(_) => b"s",
            Self::TwoTexts(_, _) => b"ss",
            Self::RegisterEvent(_) => SIGNATURE_REGISTER_EVENT.as_bytes(),
            Self::TwoIntegers(_, _) => b"iu",
            Self::RangeText(_, _) => b"ii",
            Self::Integer(_) => b"i",
            Self::DisplacementWithDefaults(_) => b"ib",
            Self::Geometry(call_arguments) => call_arguments.signature(),
            Self::Collection(call_arguments) => call_arguments.signature(),
        }
    }

    /// Writes the arguments into the body.
    ///
    /// # Errors
    /// The buffer is not enough.
    pub fn author(&self, output_writer: &mut Writer<'_>) -> Result<(), ErrorCable> {
        match self {
            Self::NothingSelected => Ok(()),
            Self::AText(one) => output_writer.write_string(one),
            Self::TwoTexts(one, two) => {
                output_writer.write_string(one)?;
                output_writer.write_string(two)
            }
            Self::RegisterEvent(input_event) => {
                write_register_event(output_writer, input_event, &PROPERTIES_REQUESTED, "")
            }
            Self::Integer(integer) | Self::DisplacementWithDefaults(integer) => {
                self.write_integer(output_writer, *integer)
            }
            Self::TwoIntegers(integer, without_sign) => output_writer
                .write_i32(*integer)
                .and_then(|()| output_writer.write_u32(*without_sign)),
            Self::RangeText(startup_state, end_point) => output_writer
                .write_i32(*startup_state)
                .and_then(|()| output_writer.write_i32(*end_point)),
            Self::Geometry(call_arguments) => call_arguments.author(output_writer),
            Self::Collection(call_arguments) => call_arguments.author(output_writer),
        }
    }

    fn write_integer(
        &self,
        output_writer: &mut Writer<'_>,
        integer: i32,
    ) -> Result<(), ErrorCable> {
        output_writer.write_i32(integer)?;
        if matches!(self, Self::DisplacementWithDefaults(_)) {
            output_writer.write_boolean(true)?;
        }
        Ok(())
    }
}
