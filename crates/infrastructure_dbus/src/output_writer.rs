//! Writer over a buffer preallocated by the caller. It never grows: if it does not fit, it fails.

use crate::alignment::Alignment;
use crate::faults::ErrorCable;
use crate::order::{Number, OrderBytes};
use crate::screen_reader::LONG_MAXIMUM_LIST;
use crate::signature::{DEPTH_MAXIMUM_TOTAL, MethodSignature, TypeUnique};
use crate::string::DirectoryPath;

/// Write cursor. Position 0 is always the first byte of the message.
///
/// The writer guarantees the format of each value, but does not know the body's signature: that the
/// values match it is the responsibility of the caller, that is, of the generated code.
#[derive(Debug)]
pub struct Writer<'a> {
    buffer_data: &'a mut [u8],
    item_position: usize,
    order: OrderBytes,
    // Containers that are open, also through variants.
    depth: u8,
}

/// Open array. It is handed to [`Escritor::cerrar_lista`], which fills in its length.
#[derive(Debug)]
#[must_use]
pub struct MarkList {
    position_long: usize,
    start_elements: usize,
}

/// Generates the public writes of numbers, all with the same form.
macro_rules! writes_numeric {
    ($($object_name:ident, $value_type:ty;)*) => {$(
        /// Aligns and writes a number in the message's byte order.
        ///
        /// # Errors
        /// [`ErrorCable::BuferInsuficiente`] if it does not fit.
        pub fn $object_name(&mut self, input_value: $value_type) -> Result<(), ErrorCable> {
            self.write_number(input_value)
        }
    )*};
}

impl<'a> Writer<'a> {
    /// Writer at the start of `bufer`, which will be the first byte of the message.
    #[must_use]
    pub fn new_item(buffer_data: &'a mut [u8], order: OrderBytes) -> Self {
        Self {
            buffer_data,
            item_position: 0,
            order,
            depth: 0,
        }
    }

    /// Bytes written from the start of the message.
    #[must_use]
    pub fn item_position(&self) -> usize {
        self.item_position
    }

    /// What has been written so far.
    #[must_use]
    pub fn written(&self) -> &[u8] {
        self.buffer_data
            .get(..self.item_position)
            .unwrap_or_default()
    }

    /// `true` if any container was left unclosed.
    #[must_use]
    pub fn has_containers_open(&self) -> bool {
        self.depth != 0
    }

    /// Delivers what was written, with the buffer's lifetime.
    #[must_use]
    pub fn en_bytes(self) -> &'a [u8] {
        self.buffer_data
            .get(..self.item_position)
            .unwrap_or_default()
    }

    /// Writes NUL padding up to the next boundary, counted from the start of the message.
    ///
    /// # Errors
    /// [`ErrorCable::BuferInsuficiente`] if it does not fit.
    #[inline]
    pub fn line_up(&mut self, alignment: Alignment) -> Result<(), ErrorCable> {
        let padding = alignment.padding(self.item_position);
        // The buffer may carry garbage from another message: the padding is always written.
        self.book(padding)?.fill(0);
        Ok(())
    }

    /// escribe un byte.
    ///
    /// # Errors
    /// [`ErrorCable::BuferInsuficiente`] if it does not fit.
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
    /// [`ErrorCable::BuferInsuficiente`] if it does not fit.
    pub fn write_descriptor(&mut self, item_index: u32) -> Result<(), ErrorCable> {
        self.write_number(item_index)
    }

    /// Aligns and writes a boolean: 32 bits that are 0 or 1.
    ///
    /// # Errors
    /// [`ErrorCable::BuferInsuficiente`] if it does not fit.
    pub fn write_boolean(&mut self, input_value: bool) -> Result<(), ErrorCable> {
        self.write_number(u32::from(input_value))
    }

    /// Writes a `STRING`. The text is already valid UTF-8, but it cannot contain a NUL inside.
    ///
    /// # Errors
    /// [`ErrorCable::NulEnCadena`] o [`ErrorCable::BuferInsuficiente`].
    pub fn write_string(&mut self, spoken_text: &str) -> Result<(), ErrorCable> {
        if spoken_text.as_bytes().contains(&0) {
            return Err(ErrorCable::NulInString);
        }
        self.write_text_with_long_u32(spoken_text.as_bytes())
    }

    /// escribe un `OBJECT_PATH`.
    ///
    /// # Errors
    /// [`ErrorCable::BuferInsuficiente`] if it does not fit.
    pub fn write_path(&mut self, file_path: DirectoryPath<'_>) -> Result<(), ErrorCable> {
        self.write_text_with_long_u32(file_path.bytes())
    }

    /// Writes a `SIGNATURE`.
    ///
    /// # Errors
    /// [`ErrorCable::BuferInsuficiente`] if it does not fit.
    pub fn write_signature(&mut self, signature: MethodSignature<'_>) -> Result<(), ErrorCable> {
        self.write_signature_raw(signature.bytes())
    }

    /// Writes bytes as they are, without aligning. Useful for the contents of an `ay`.
    ///
    /// # Errors
    /// [`ErrorCable::BuferInsuficiente`] if it does not fit.
    pub fn emit_bytes(&mut self, bytes: &[u8]) -> Result<(), ErrorCable> {
        self.book(bytes.len())?.copy_from_slice(bytes);
        Ok(())
    }

    /// Opens an array of elements of the requested type: writes the provisional length and the
    /// padding of the element, which is written even if the array ends up empty.
    ///
    /// # Errors
    /// [`ErrorCable::ProfundidadTotalExcedida`] o [`ErrorCable::BuferInsuficiente`].
    pub fn open_list(&mut self, element: TypeUnique<'_>) -> Result<MarkList, ErrorCable> {
        self.raise_depth()?;
        self.write_number(0_u32)?;
        // The length has just been written: it is always 4 bytes before.
        let position_long = self.item_position.saturating_sub(size_of::<u32>());
        self.line_up(element.alignment())?;
        Ok(MarkList {
            position_long,
            start_elements: self.item_position,
        })
    }

    /// Closes an array and fills in its length, which does not count the initial padding.
    ///
    /// # Errors
    /// [`ErrorCable::ListaDemasiadoLarga`] if the limit is exceeded.
    pub fn close_list(
        &mut self,
        MarkList {
            position_long,
            start_elements,
        }: MarkList,
    ) -> Result<(), ErrorCable> {
        let length = self.item_position.saturating_sub(start_elements);
        if length > LONG_MAXIMUM_LIST {
            return Err(ErrorCable::ListTooMuchLong { length });
        }
        self.patch_long(position_long, length)?;
        self.lower_depth();
        Ok(())
    }

    /// Opens a struct or a dictionary entry, which are written the same way.
    ///
    /// # Errors
    /// [`ErrorCable::ProfundidadTotalExcedida`] o [`ErrorCable::BuferInsuficiente`].
    pub fn open_structure(&mut self) -> Result<(), ErrorCable> {
        self.raise_depth()?;
        self.line_up(Alignment::Eight)
    }

    /// Closes a struct or a dictionary entry.
    pub fn close_structure(&mut self) {
        self.lower_depth();
    }

    /// Opens a variant of the requested type: writes its signature. The value follows.
    ///
    /// # Errors
    /// [`ErrorCable::ProfundidadTotalExcedida`] o [`ErrorCable::BuferInsuficiente`].
    pub fn open_variant(&mut self, value_type: TypeUnique<'_>) -> Result<(), ErrorCable> {
        self.raise_depth()?;
        self.write_signature_raw(value_type.bytes())
    }

    /// Closes a variant.
    pub fn close_variant(&mut self) {
        self.lower_depth();
    }

    /// escribe largo, texto y nul.
    pub(crate) fn write_text_with_long_u32(
        &mut self,
        spoken_text: &[u8],
    ) -> Result<(), ErrorCable> {
        let length =
            u32::try_from(spoken_text.len()).map_err(|_| ErrorCable::MessageTooMuchLong {
                length: spoken_text.len(),
            })?;
        self.write_number(length)?;
        self.emit_bytes(spoken_text)?;
        self.write_byte(0)
    }

    /// Writes an already valid signature: a one-byte length, the text and a NUL.
    pub(crate) fn write_signature_raw(&mut self, signature: &[u8]) -> Result<(), ErrorCable> {
        let length =
            u8::try_from(signature.len()).map_err(|_| ErrorCable::SignatureTooMuchLong {
                length: signature.len(),
            })?;
        self.write_byte(length)?;
        self.emit_bytes(signature)?;
        self.write_byte(0)
    }

    /// Writes a length in an already written position, without moving the cursor.
    pub(crate) fn patch_long(
        &mut self,
        item_position: usize,
        length: usize,
    ) -> Result<(), ErrorCable> {
        let error = ErrorCable::MessageTooMuchLong { length };
        let bytes = u32::try_from(length)
            .map_err(|_| error)?
            .a_bytes(self.order);
        let end_point = item_position.checked_add(bytes.len()).ok_or(error)?;
        let destination = self
            .buffer_data
            .get_mut(item_position..end_point)
            .ok_or(error)?;
        destination.copy_from_slice(&bytes);
        Ok(())
    }

    fn raise_depth(&mut self) -> Result<(), ErrorCable> {
        if self.depth >= DEPTH_MAXIMUM_TOTAL {
            return Err(ErrorCable::DepthTotalExceeded);
        }
        self.depth = self.depth.saturating_add(1);
        Ok(())
    }

    fn lower_depth(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    fn write_number<T: Number>(&mut self, input_value: T) -> Result<(), ErrorCable> {
        self.line_up(T::ALIGNMENT)?;
        self.emit_bytes(input_value.a_bytes(self.order).as_ref())
    }

    fn book(&mut self, length: usize) -> Result<&mut [u8], ErrorCable> {
        let available_item = self.buffer_data.len();
        let error = ErrorCable::BufferInsufficient {
            necessary: self.item_position.saturating_add(length),
            available_item,
        };
        let end_point = self.item_position.checked_add(length).ok_or(error)?;
        let view = self
            .buffer_data
            .get_mut(self.item_position..end_point)
            .ok_or(error)?;
        self.item_position = end_point;
        Ok(view)
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;
    use crate::screen_reader::Reader;

    #[test]
    fn aligns_like_reader_in_both_byte_orders() {
        for order in [OrderBytes::Small, OrderBytes::Large] {
            let mut buffer_data = [0xee_u8; 32];
            let mut output_writer = Writer::new_item(&mut buffer_data, order);
            output_writer.write_byte(1).unwrap();
            output_writer.write_u16(2).unwrap();
            output_writer.write_u32(3).unwrap();
            output_writer.write_u64(4).unwrap();
            output_writer.write_boolean(true).unwrap();
            output_writer.write_i16(-5).unwrap();
            output_writer.write_double(1.5).unwrap();
            let length = output_writer.item_position();
            assert_eq!(length, 32);

            let mut reader = Reader::new_item(&buffer_data, order);
            assert_eq!(reader.read_byte(), Ok(1));
            assert_eq!(reader.read_u16(), Ok(2));
            assert_eq!(reader.read_u32(), Ok(3));
            assert_eq!(reader.read_u64(), Ok(4));
            assert_eq!(reader.read_boolean(), Ok(true));
            assert_eq!(reader.read_i16(), Ok(-5));
            assert_eq!(reader.read_double().unwrap().to_bits(), 1.5_f64.to_bits());
            assert_eq!(reader.remaining(), 0);
        }
    }

    #[test]
    fn overwrites_buffer_garbage_with_nul_padding() {
        let mut buffer_data = [0xee_u8; 8];
        let mut output_writer = Writer::new_item(&mut buffer_data, OrderBytes::Large);
        output_writer.write_byte(1).unwrap();
        output_writer.write_u32(2).unwrap();
        assert_eq!(output_writer.written(), [1, 0, 0, 0, 0, 0, 0, 2]);
    }

    #[test]
    fn fails_without_growing_when_data_does_not_fit() {
        let mut buffer_data = [0_u8; 3];
        let mut output_writer = Writer::new_item(&mut buffer_data, OrderBytes::Small);
        assert_eq!(
            output_writer.write_u32(1),
            Err(ErrorCable::BufferInsufficient {
                necessary: 4,
                available_item: 3
            })
        );
        assert_eq!(output_writer.item_position(), 0);
    }

    #[test]
    fn padding_is_also_excluded() {
        let mut buffer_data = [0_u8; 2];
        let mut output_writer = Writer::new_item(&mut buffer_data, OrderBytes::Small);
        output_writer.write_byte(1).unwrap();
        assert!(output_writer.line_up(Alignment::Eight).is_err());
    }
    fn value_type(spoken_text: &str) -> TypeUnique<'_> {
        TypeUnique::new_item(spoken_text.as_bytes()).unwrap()
    }

    #[test]
    fn writes_specification_string_example() {
        let mut buffer_data = [0xee_u8; 24];
        let mut output_writer = Writer::new_item(&mut buffer_data, OrderBytes::Small);
        output_writer.write_string("foo").unwrap();
        output_writer.write_string("+").unwrap();
        output_writer.write_string("bar").unwrap();
        assert_eq!(
            output_writer.written(),
            [
                0x03, 0x00, 0x00, 0x00, b'f', b'o', b'o', 0x00, // foo
                0x01, 0x00, 0x00, 0x00, b'+', 0x00, 0x00, 0x00, // + y dos de relleno
                0x03, 0x00, 0x00, 0x00, b'b', b'a', b'r', 0x00, // bar
            ]
        );
    }

    #[test]
    fn writes_specification_list_example() {
        let mut buffer_data = [0xee_u8; 16];
        let mut output_writer = Writer::new_item(&mut buffer_data, OrderBytes::Large);
        let listing = output_writer.open_list(value_type("t")).unwrap();
        output_writer.write_u64(5).unwrap();
        output_writer.close_list(listing).unwrap();
        assert_eq!(
            output_writer.written(),
            [0, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 5]
        );
    }

    #[test]
    fn writes_specification_variant_example() {
        let mut buffer_data = [0xee_u8; 16];
        let mut output_writer = Writer::new_item(&mut buffer_data, OrderBytes::Large);
        output_writer.open_variant(value_type("t")).unwrap();
        output_writer.write_u64(5).unwrap();
        output_writer.close_variant();
        assert_eq!(
            output_writer.written(),
            [1, b't', 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 5]
        );
    }

    #[test]
    fn empty_list_has_padding_and_zero_length() {
        let mut buffer_data = [0xee_u8; 8];
        let mut output_writer = Writer::new_item(&mut buffer_data, OrderBytes::Small);
        let listing = output_writer.open_list(value_type("(ii)")).unwrap();
        output_writer.close_list(listing).unwrap();
        assert_eq!(output_writer.written(), [0; 8]);
    }

    #[test]
    fn list_length_includes_padding_between_elements() {
        let mut buffer_data = [0_u8; 32];
        let mut output_writer = Writer::new_item(&mut buffer_data, OrderBytes::Small);
        let listing = output_writer.open_list(value_type("(y)")).unwrap();
        for input_value in [1, 2] {
            output_writer.open_structure().unwrap();
            output_writer.write_byte(input_value).unwrap();
            output_writer.close_structure();
        }
        output_writer.close_list(listing).unwrap();
        // 8 for the first element with its padding, plus 1 for the second.
        assert_eq!(output_writer.written()[..4], 9_u32.to_le_bytes());
    }

    #[test]
    fn refuses_to_write_string_containing_nul() {
        let mut buffer_data = [0_u8; 16];
        let mut output_writer = Writer::new_item(&mut buffer_data, OrderBytes::Small);
        assert_eq!(
            output_writer.write_string("a\0b"),
            Err(ErrorCable::NulInString)
        );
        assert_eq!(output_writer.item_position(), 0);
    }

    #[test]
    fn respects_depth_limit_and_releases_it_on_close() {
        let mut buffer_data = [0_u8; 1024];
        let mut output_writer = Writer::new_item(&mut buffer_data, OrderBytes::Small);
        for _ in 0..64 {
            output_writer.open_variant(value_type("v")).unwrap();
        }
        assert_eq!(
            output_writer.open_structure(),
            Err(ErrorCable::DepthTotalExceeded)
        );
        output_writer.close_variant();
        assert!(output_writer.open_structure().is_ok());
        assert!(output_writer.has_containers_open());
    }

    #[test]
    fn respects_list_length_limit() {
        let mut buffer_data = vec![0_u8; LONG_MAXIMUM_LIST + 16];
        let mut output_writer = Writer::new_item(&mut buffer_data, OrderBytes::Small);
        let listing = output_writer.open_list(value_type("y")).unwrap();
        output_writer
            .emit_bytes(&vec![1; LONG_MAXIMUM_LIST])
            .unwrap();
        output_writer.write_byte(1).unwrap();
        assert_eq!(
            output_writer.close_list(listing),
            Err(ErrorCable::ListTooMuchLong {
                length: LONG_MAXIMUM_LIST + 1
            })
        );
    }

    #[test]
    fn list_at_exact_limit_is_accepted() {
        let mut buffer_data = vec![0_u8; LONG_MAXIMUM_LIST + 16];
        let mut output_writer = Writer::new_item(&mut buffer_data, OrderBytes::Small);
        let listing = output_writer.open_list(value_type("y")).unwrap();
        output_writer
            .emit_bytes(&vec![1; LONG_MAXIMUM_LIST])
            .unwrap();
        assert!(output_writer.close_list(listing).is_ok());
    }

    #[test]
    fn returns_exactly_written_bytes() {
        let mut buffer_data = [0_u8; 8];
        let mut output_writer = Writer::new_item(&mut buffer_data, OrderBytes::Small);
        output_writer.write_byte(1).unwrap();
        assert_eq!(output_writer.en_bytes(), [1]);
    }
}
