//! Reading of the simple values, one method for each type of the wire.

use super::Reader;
use crate::faults::ErrorCable;
use crate::signature::MethodSignature;
use crate::string::{DirectoryPath, StringValue};

/// Generates the public numeric reads, all with the same shape.
macro_rules! readings_numeric {
    ($($object_name:ident, $value_type:ty;)*) => {$(
        /// Aligns and reads a number in the byte order of the message.
        ///
        /// # Errors
        /// [`ErrorCable::OutsideOfRange`] with no bytes, or [`ErrorCable::PaddingNoNull`].
        pub fn $object_name(&mut self) -> Result<$value_type, ErrorCable> {
            self.read_number()
        }
    )*};
}

impl<'a> Reader<'a> {
    /// Reads a byte.
    ///
    /// # Errors
    /// [`ErrorCable::OutsideOfRange`] if no bytes are left.
    pub fn read_byte(&mut self) -> Result<u8, ErrorCable> {
        let error = self.outside_of_range(1);
        self.record(1)?.first().copied().ok_or(error)
    }

    readings_numeric! {
        read_i16, i16;
        read_u16, u16;
        read_i32, i32;
        read_u32, u32;
        read_i64, i64;
        read_u64, u64;
        read_double, f64;
    }

    /// Aligns and reads a descriptor index, which travels as a `UINT32`.
    ///
    /// # Errors
    /// [`ErrorCable::OutsideOfRange`] with no bytes, or [`ErrorCable::PaddingNoNull`].
    pub fn read_descriptor(&mut self) -> Result<u32, ErrorCable> {
        self.read_number()
    }

    /// Aligns and reads a boolean: 32 bits of which only 0 and 1 are valid.
    ///
    /// # Errors
    /// [`ErrorCable::BooleanInvalid`], in addition to the number errors.
    pub fn read_boolean(&mut self) -> Result<bool, ErrorCable> {
        match self.read_u32()? {
            0 => Ok(false),
            1 => Ok(true),
            input_value => Err(ErrorCable::BooleanInvalid { input_value }),
        }
    }

    /// Reads a `STRING` without copying it. The UTF-8 is validated only in [`StringValue::spoken_text`].
    ///
    /// # Errors
    /// [`ErrorCable::StringWithoutNul`], in addition to the number errors.
    pub fn read_string(&mut self) -> Result<StringValue<'a>, ErrorCable> {
        Ok(StringValue::new(self.read_text_with_long_u32()?))
    }

    /// Reads an `OBJECT_PATH` without copying it. The path rule is validated here, because it is
    /// ASCII.
    ///
    /// # Errors
    /// [`ErrorCable::PathInvalidates`], in addition to the string errors.
    pub fn read_path(&mut self) -> Result<DirectoryPath<'a>, ErrorCable> {
        DirectoryPath::new(self.read_text_with_long_u32()?)
    }

    /// Reads and validates a `SIGNATURE` without copying it.
    ///
    /// # Errors
    /// Any signature rule, [`ErrorCable::OutsideOfRange`] or [`ErrorCable::StringWithoutNul`].
    pub fn read_signature(&mut self) -> Result<MethodSignature<'a>, ErrorCable> {
        let length = self.read_byte()?;
        MethodSignature::new(self.extract_text(usize::from(length))?)
    }
}
