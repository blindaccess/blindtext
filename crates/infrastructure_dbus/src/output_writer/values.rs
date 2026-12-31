//! Writing of the simple values, one method for each type of the wire.

use super::Writer;
use crate::faults::ErrorCable;
use crate::signature::MethodSignature;
use crate::string::DirectoryPath;

/// Generates the public writes of numbers, all with the same form.
macro_rules! writes_numeric {
    ($($object_name:ident, $value_type:ty;)*) => {$(
        /// Aligns and writes a number in the message's byte order.
        ///
        /// # Errors
        /// [`ErrorCable::BufferInsufficient`] if it does not fit.
        pub fn $object_name(&mut self, input_value: $value_type) -> Result<(), ErrorCable> {
            self.write_number(input_value)
        }
    )*};
}

impl Writer<'_> {
    /// Writes a byte.
    ///
    /// # Errors
    /// [`ErrorCable::BufferInsufficient`] if it does not fit.
    pub fn write_byte(&mut self, input_value: u8) -> Result<(), ErrorCable> {
        self.book(1)?.fill(input_value);
        Ok(())
    }

    writes_numeric! {
        write_i16, i16;
        write_u16, u16;
        write_i32, i32;
        write_u32, u32;
        write_i64, i64;
        write_u64, u64;
        write_double, f64;
    }

    /// Aligns and writes a descriptor index, which travels as a `UINT32`.
    ///
    /// # Errors
    /// [`ErrorCable::BufferInsufficient`] if it does not fit.
    pub fn write_descriptor(&mut self, item_index: u32) -> Result<(), ErrorCable> {
        self.write_number(item_index)
    }

    /// Aligns and writes a boolean: 32 bits that are 0 or 1.
    ///
    /// # Errors
    /// [`ErrorCable::BufferInsufficient`] if it does not fit.
    pub fn write_boolean(&mut self, input_value: bool) -> Result<(), ErrorCable> {
        self.write_number(u32::from(input_value))
    }

    /// Writes a `STRING`. The text is already valid UTF-8, but it cannot contain a NUL inside.
    ///
    /// # Errors
    /// [`ErrorCable::NulInString`] o [`ErrorCable::BufferInsufficient`].
    pub fn write_string(&mut self, spoken_text: &str) -> Result<(), ErrorCable> {
        if spoken_text.as_bytes().contains(&0) {
            return Err(ErrorCable::NulInString);
        }
        self.write_text_with_long_u32(spoken_text.as_bytes())
    }

    /// Writes an `OBJECT_PATH`.
    ///
    /// # Errors
    /// [`ErrorCable::BufferInsufficient`] if it does not fit.
    pub fn write_path(&mut self, file_path: DirectoryPath<'_>) -> Result<(), ErrorCable> {
        self.write_text_with_long_u32(file_path.bytes())
    }

    /// Writes a `SIGNATURE`.
    ///
    /// # Errors
    /// [`ErrorCable::BufferInsufficient`] if it does not fit.
    pub fn write_signature(&mut self, signature: MethodSignature<'_>) -> Result<(), ErrorCable> {
        self.write_signature_raw(signature.bytes())
    }
}
