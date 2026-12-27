//! Message reader: a cursor that delivers borrowed views over the input buffer.

use crate::alignment::Alignment;
use crate::faults::ErrorCable;
use crate::order::{Number, OrderBytes};
use crate::signature::{DEPTH_MAXIMUM_TOTAL, MethodSignature, TypeUnique};
use crate::string::{DirectoryPath, StringValue};

/// Cap on the length in bytes of a list.
pub const LONG_MAXIMUM_LIST: usize = 1 << 26;

/// Cursor over a message. Position 0 is always the first byte of the message.
///
/// After an error the cursor is left at a meaningless position: it must be discarded.
#[derive(Clone, Copy, Debug)]
pub struct Reader<'a> {
    project_data: &'a [u8],
    item_position: usize,
    order: OrderBytes,
    // Containers that are open, also through variants.
    depth: u8,
}

/// Generates the public numeric reads, all with the same shape.
macro_rules! readings_numeric {
    ($($object_name:ident, $value_type:ty;)*) => {$(
        /// Aligns and reads a number in the byte order of the message.
        ///
        /// # Errors
        /// [`ErrorCable::FueraDeRango`] with no bytes, or [`ErrorCable::RellenoNoNulo`].
        pub fn $object_name(&mut self) -> Result<$value_type, ErrorCable> {
            self.read_number()
        }
    )*};
}

impl<'a> Reader<'a> {
    /// Reader at the start of `datos`, which must begin at the first byte of the message.
    #[must_use]
    pub fn new_item(project_data: &'a [u8], order: OrderBytes) -> Self {
        Self {
            project_data,
            item_position: 0,
            order,
            depth: 0,
        }
    }

    /// Reader at the start of a message, with the byte order given by its first byte.
    ///
    /// # Errors
    /// [`ErrorCable::FueraDeRango`] with no bytes, or [`ErrorCable::MarcaOrdenInvalida`].
    pub fn of_message(project_data: &'a [u8]) -> Result<Self, ErrorCable> {
        let mark = *project_data.first().ok_or(ErrorCable::OutsideOfRange {
            item_position: 0,
            request: 1,
        })?;
        Ok(Self::new_item(project_data, OrderBytes::from_mark(mark)?))
    }

    /// Byte order of the message.
    #[must_use]
    pub fn order(&self) -> OrderBytes {
        self.order
    }

    /// Bytes read from the start of the message.
    #[must_use]
    pub fn item_position(&self) -> usize {
        self.item_position
    }

    /// Bytes left to read.
    #[must_use]
    pub fn remaining(&self) -> usize {
        self.project_data.len().saturating_sub(self.item_position)
    }

    /// Delivers the next `largo` bytes without copying them, and advances.
    ///
    /// # Errors
    /// [`ErrorCable::FueraDeRango`] if that many bytes are not left. The cursor does not move.
    pub fn record(&mut self, length: usize) -> Result<&'a [u8], ErrorCable> {
        let error = self.outside_of_range(length);
        let end_point = self.item_position.checked_add(length).ok_or(error)?;
        let view = self
            .project_data
            .get(self.item_position..end_point)
            .ok_or(error)?;
        self.item_position = end_point;
        Ok(view)
    }

    /// Advances to the next boundary, counted from the start of the message. The padding must be
    /// null.
    ///
    /// # Errors
    /// [`ErrorCable::FueraDeRango`] with no bytes, or [`ErrorCable::RellenoNoNulo`].
    #[inline]
    pub fn line_up(&mut self, alignment: Alignment) -> Result<(), ErrorCable> {
        let padding = alignment.padding(self.item_position);
        if padding != 0 {
            let item_position = self.item_position;
            if self.record(padding)?.iter().any(|&byte| byte != 0) {
                return Err(ErrorCable::PaddingNoNull { item_position });
            }
        }
        Ok(())
    }

    /// lee un byte.
    ///
    /// # Errors
    /// [`ErrorCable::FueraDeRango`] if no bytes are left.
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
    /// [`ErrorCable::FueraDeRango`] with no bytes, or [`ErrorCable::RellenoNoNulo`].
    pub fn read_descriptor(&mut self) -> Result<u32, ErrorCable> {
        self.read_number()
    }

    /// Aligns and reads a boolean: 32 bits of which only 0 and 1 are valid.
    ///
    /// # Errors
    /// [`ErrorCable::BooleanoInvalido`], in addition to the number errors.
    pub fn read_boolean(&mut self) -> Result<bool, ErrorCable> {
        match self.read_u32()? {
            0 => Ok(false),
            1 => Ok(true),
            input_value => Err(ErrorCable::BooleanInvalid { input_value }),
        }
    }

    /// Reads a `STRING` without copying it. The UTF-8 is validated only in [`Cadena::texto`].
    ///
    /// # Errors
    /// [`ErrorCable::CadenaSinNul`], in addition to the number errors.
    pub fn read_string(&mut self) -> Result<StringValue<'a>, ErrorCable> {
        Ok(StringValue::new_instance(self.read_text_with_long_u32()?))
    }

    /// Reads an `OBJECT_PATH` without copying it. The path rule is validated here, because it is
    /// ASCII.
    ///
    /// # Errors
    /// [`ErrorCable::RutaInvalida`], in addition to the string errors.
    pub fn read_path(&mut self) -> Result<DirectoryPath<'a>, ErrorCable> {
        DirectoryPath::new_instance(self.read_text_with_long_u32()?)
    }

    /// Reads and validates a `SIGNATURE` without copying it.
    ///
    /// # Errors
    /// Any signature rule, [`ErrorCable::FueraDeRango`] or [`ErrorCable::CadenaSinNul`].
    pub fn read_signature(&mut self) -> Result<MethodSignature<'a>, ErrorCable> {
        let length = self.read_byte()?;
        MethodSignature::new_instance(self.extract_text(usize::from(length))?)
    }

    /// Reads the signature of a variant, which must be a single complete type.
    pub(crate) fn read_type_unique(&mut self) -> Result<TypeUnique<'a>, ErrorCable> {
        let length = self.read_byte()?;
        TypeUnique::new_item(self.extract_text(usize::from(length))?)
    }

    /// Copies this cursor one level of container deeper.
    pub(crate) fn inside(&self) -> Result<Self, ErrorCable> {
        if self.depth >= DEPTH_MAXIMUM_TOTAL {
            return Err(ErrorCable::DepthTotalExceeded);
        }
        Ok(Self {
            depth: self.depth.saturating_add(1),
            ..*self
        })
    }

    /// Reads the length and padding of a list, and returns a cursor bounded to its elements. This
    /// cursor is left after the list, without having looked inside it.
    pub(crate) fn enter_list(&mut self, element: TypeUnique<'a>) -> Result<Self, ErrorCable> {
        let mut interior = self.inside()?;
        let length = self.read_long()?;
        if length > LONG_MAXIMUM_LIST {
            return Err(ErrorCable::ListTooMuchLong { length });
        }
        self.line_up(element.alignment())?;
        interior.item_position = self.item_position;
        self.record(length)?;
        interior.project_data = self
            .project_data
            .get(..self.item_position)
            .unwrap_or_default();
        Ok(interior)
    }

    /// Moves this cursor to where `otro` got to, which walked the same buffer.
    pub(crate) fn reach(&mut self, other_item: &Self) {
        self.item_position = other_item.item_position;
    }

    pub(crate) fn read_text_with_long_u32(&mut self) -> Result<&'a [u8], ErrorCable> {
        let length = self.read_long()?;
        self.extract_text(length)
    }

    /// Reads a `UINT32` used as a length. The project is 64-bit: it is never truncated.
    pub(crate) fn read_long(&mut self) -> Result<usize, ErrorCable> {
        let item_position = self.item_position;
        let length = self.read_u32()?;
        usize::try_from(length).map_err(|_| ErrorCable::OutsideOfRange {
            item_position,
            request: usize::MAX,
        })
    }

    /// Takes `largo` bytes plus the final null, which is not part of the text.
    pub(crate) fn extract_text(&mut self, length: usize) -> Result<&'a [u8], ErrorCable> {
        let spoken_text = self.record(length)?;
        let item_position = self.item_position;
        match self.read_byte()? {
            0 => Ok(spoken_text),
            _ => Err(ErrorCable::StringWithoutNul { item_position }),
        }
    }

    fn read_number<T: Number>(&mut self) -> Result<T, ErrorCable> {
        self.line_up(T::ALIGNMENT)?;
        let length = size_of::<T::Bytes>();
        let error = self.outside_of_range(length);
        let bytes = T::Bytes::try_from(self.record(length)?).map_err(|_| error)?;
        Ok(T::desde_bytes(bytes, self.order))
    }

    fn outside_of_range(&self, request: usize) -> ErrorCable {
        ErrorCable::OutsideOfRange {
            item_position: self.item_position,
            request,
        }
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    #[test]
    fn returns_views_into_same_buffer_without_copying() {
        let project_data = [1_u8, 2, 3, 4];
        let mut reader = Reader::new_item(&project_data, OrderBytes::Small);
        assert_eq!(reader.read_byte(), Ok(1));
        let view = reader.record(2).unwrap();
        assert_eq!(view, [2, 3]);
        assert!(core::ptr::eq(view.as_ptr(), &raw const project_data[1]));
        assert_eq!(reader.item_position(), 3);
        assert_eq!(reader.remaining(), 1);
    }

    #[test]
    fn out_of_range_read_does_not_move_cursor() {
        let project_data = [1_u8, 2];
        let mut reader = Reader::new_item(&project_data, OrderBytes::Small);
        assert_eq!(
            reader.record(3),
            Err(ErrorCable::OutsideOfRange {
                item_position: 0,
                request: 3
            })
        );
        assert_eq!(reader.item_position(), 0);
        reader.record(2).unwrap();
        assert_eq!(
            reader.read_byte(),
            Err(ErrorCable::OutsideOfRange {
                item_position: 2,
                request: 1
            })
        );
        assert_eq!(reader.item_position(), 2);
    }

    #[test]
    fn extreme_length_does_not_overflow() {
        let project_data = [1_u8, 2];
        let mut reader = Reader::new_item(&project_data, OrderBytes::Small);
        reader.read_byte().unwrap();
        assert!(reader.record(usize::MAX).is_err());
    }

    #[test]
    fn reading_zero_bytes_at_end_is_valid() {
        let mut reader = Reader::new_item(&[], OrderBytes::Small);
        assert_eq!(reader.record(0), Ok(&[][..]));
        assert_eq!(reader.remaining(), 0);
    }
    #[test]
    fn reads_same_number_in_both_byte_orders() {
        let compact_object = 0x0102_0304_u32.to_le_bytes();
        let large = 0x0102_0304_u32.to_be_bytes();
        assert_eq!(
            Reader::new_item(&compact_object, OrderBytes::Small).read_u32(),
            Ok(0x0102_0304)
        );
        assert_eq!(
            Reader::new_item(&large, OrderBytes::Large).read_u32(),
            Ok(0x0102_0304)
        );
        assert_eq!(
            Reader::new_item(&large, OrderBytes::Small).read_u32(),
            Ok(0x0403_0201)
        );
    }

    #[test]
    fn first_message_byte_determines_byte_order() {
        let compact_object = [b'l', 0, 0, 0];
        let large = [b'B', 0, 0, 0];
        assert_eq!(
            Reader::of_message(&compact_object).unwrap().order(),
            OrderBytes::Small
        );
        assert_eq!(
            Reader::of_message(&large).unwrap().order(),
            OrderBytes::Large
        );
    }

    #[test]
    fn rejects_unknown_order_marker_and_empty_message() {
        assert_eq!(
            Reader::of_message(b"x").unwrap_err(),
            ErrorCable::MarkOrderInvalidates { mark: b'x' }
        );
        assert!(matches!(
            Reader::of_message(&[]),
            Err(ErrorCable::OutsideOfRange { .. })
        ));
    }

    #[test]
    fn reads_all_sizes_as_signed_values() {
        let project_data = [
            0xff, 0xfe, // i16
            0, 0, // relleno hasta 4
            0xff, 0xff, 0xff, 0xfd, // i32
            0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xfc, // i64
        ];
        let mut reader = Reader::new_item(&project_data, OrderBytes::Large);
        assert_eq!(reader.read_i16(), Ok(-2));
        assert_eq!(reader.read_i32(), Ok(-3));
        assert_eq!(reader.read_i64(), Ok(-4));
    }

    #[test]
    fn reads_f64_values_by_bit_pattern() {
        let project_data = 1.5_f64.to_be_bytes();
        let fetched_value = Reader::new_item(&project_data, OrderBytes::Large)
            .read_double()
            .unwrap();
        assert_eq!(fetched_value.to_bits(), 1.5_f64.to_bits());
    }

    #[test]
    fn boolean_accepts_only_zero_and_one() {
        let read_from = |input_value: u32| {
            Reader::new_item(&input_value.to_le_bytes(), OrderBytes::Small).read_boolean()
        };
        assert_eq!(read_from(0), Ok(false));
        assert_eq!(read_from(1), Ok(true));
        assert_eq!(
            read_from(2),
            Err(ErrorCable::BooleanInvalid { input_value: 2 })
        );
    }

    #[test]
    fn truncated_number_does_not_move_cursor() {
        let mut reader = Reader::new_item(&[1, 2, 3], OrderBytes::Small);
        assert!(reader.read_u32().is_err());
        assert_eq!(reader.item_position(), 0);
    }
    #[test]
    fn aligns_offsets_from_message_start() {
        let project_data = [9_u8, 0, 0, 0, 7, 0, 0, 0];
        let mut reader = Reader::new_item(&project_data, OrderBytes::Small);
        reader.read_byte().unwrap();
        assert_eq!(reader.read_u32(), Ok(7));
        assert_eq!(reader.item_position(), 8);
    }

    #[test]
    fn does_not_pad_when_already_at_boundary() {
        let project_data = [0_u8; 16];
        let mut reader = Reader::new_item(&project_data, OrderBytes::Small);
        reader.record(8).unwrap();
        reader.line_up(Alignment::Eight).unwrap();
        assert_eq!(reader.item_position(), 8);
    }

    #[test]
    fn rejects_garbage_in_padding() {
        let project_data = [9_u8, 0, 1, 0, 7, 0, 0, 0];
        let mut reader = Reader::new_item(&project_data, OrderBytes::Small);
        reader.read_byte().unwrap();
        assert_eq!(
            reader.read_u32(),
            Err(ErrorCable::PaddingNoNull { item_position: 1 })
        );
    }

    #[test]
    fn truncated_padding_is_out_of_range() {
        let project_data = [9_u8, 0];
        let mut reader = Reader::new_item(&project_data, OrderBytes::Small);
        reader.read_byte().unwrap();
        assert!(matches!(
            reader.line_up(Alignment::Eight),
            Err(ErrorCable::OutsideOfRange { .. })
        ));
    }
    #[test]
    fn reads_specification_string_example() {
        let project_data = [
            0x03, 0x00, 0x00, 0x00, b'f', b'o', b'o', 0x00, // foo
            0x01, 0x00, 0x00, 0x00, b'+', 0x00, 0x00, 0x00, // + y dos de relleno
            0x03, 0x00, 0x00, 0x00, b'b', b'a', b'r', 0x00, // bar
        ];
        let mut reader = Reader::new_item(&project_data, OrderBytes::Small);
        assert_eq!(reader.read_string().unwrap().spoken_text(), Ok("foo"));
        assert_eq!(reader.read_string().unwrap().spoken_text(), Ok("+"));
        assert_eq!(reader.read_string().unwrap().spoken_text(), Ok("bar"));
        assert_eq!(reader.remaining(), 0);
    }

    #[test]
    fn string_is_a_view_into_buffer() {
        let project_data = [0, 0, 0, 2, b'h', b'i', 0];
        let string = Reader::new_item(&project_data, OrderBytes::Large)
            .read_string()
            .unwrap();
        assert_eq!(string.bytes(), b"hi");
        assert!(core::ptr::eq(
            string.bytes().as_ptr(),
            &raw const project_data[4]
        ));
    }

    #[test]
    fn read_skips_utf8_validation_and_keeps_raw_bytes_available() {
        let project_data = [2, 0, 0, 0, 0xff, 0xfe, 0];
        let string = Reader::new_item(&project_data, OrderBytes::Small)
            .read_string()
            .unwrap();
        assert_eq!(string.bytes(), [0xff, 0xfe]);
        assert_eq!(
            string.spoken_text(),
            Err(ErrorCable::Utf8Invalid { valid_until: 0 })
        );
    }

    #[test]
    fn string_requires_trailing_nul() {
        let project_data = [1, 0, 0, 0, b'a', b'b'];
        assert_eq!(
            Reader::new_item(&project_data, OrderBytes::Small).read_string(),
            Err(ErrorCable::StringWithoutNul { item_position: 5 })
        );
    }

    #[test]
    fn lying_length_never_reads_past_buffer() {
        let project_data = [0xff, 0xff, 0xff, 0xff, b'a', 0];
        assert!(matches!(
            Reader::new_item(&project_data, OrderBytes::Small).read_string(),
            Err(ErrorCable::OutsideOfRange { .. })
        ));
    }

    #[test]
    fn empty_string_is_valid() {
        let project_data = [0, 0, 0, 0, 0];
        let string = Reader::new_item(&project_data, OrderBytes::Small)
            .read_string()
            .unwrap();
        assert_eq!(string.spoken_text(), Ok(""));
    }

    #[test]
    fn reads_valid_paths_and_rejects_invalid_ones() {
        let project_data = [4, 0, 0, 0, b'/', b'a', b'/', b'b', 0];
        let file_path = Reader::new_item(&project_data, OrderBytes::Small)
            .read_path()
            .unwrap();
        assert_eq!(file_path.spoken_text(), "/a/b");
        let invalidates = [2, 0, 0, 0, b'/', b'/', 0];
        assert_eq!(
            Reader::new_item(&invalidates, OrderBytes::Small).read_path(),
            Err(ErrorCable::PathInvalidates)
        );
    }

    #[test]
    fn signature_is_one_byte_long_and_needs_no_alignment() {
        let project_data = [9, 3, b'a', b'(', b'i', b')', 0][..6].to_vec();
        let mut reader = Reader::new_item(&project_data, OrderBytes::Small);
        reader.read_byte().unwrap();
        // The short text in the signature fails on the null, not on alignment.
        assert_eq!(
            reader.read_signature(),
            Err(ErrorCable::StringWithoutNul { item_position: 5 })
        );
        let project_data = [9, 2, b'a', b'i', 0];
        let mut reader = Reader::new_item(&project_data, OrderBytes::Small);
        reader.read_byte().unwrap();
        assert_eq!(reader.read_signature().unwrap().bytes(), b"ai");
    }

    #[test]
    fn rejects_invalid_wire_signature() {
        let project_data = [2, b'a', b'a', 0];
        assert_eq!(
            Reader::new_item(&project_data, OrderBytes::Small).read_signature(),
            Err(ErrorCable::SignatureIncomplete)
        );
    }
}
