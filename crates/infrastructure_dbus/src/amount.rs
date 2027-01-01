//! Values guided by the signature: variants, structs, arrays and dictionaries, with iterators.

use crate::alignment::Alignment;
use crate::faults::ErrorCable;
use crate::screen_reader::Reader;
use crate::signature::{MethodSignature, TypeUnique, Types};
use crate::string::{DirectoryPath, StringValue};

/// A value from the wire. Containers are lazy: they are not decoded until iterated.
#[derive(Clone, Debug)]
pub enum Amount<'a> {
    Byte(u8),
    Boolean(bool),
    I16(i16),
    U16(u16),
    I32(i32),
    U32(u32),
    I64(i64),
    U64(u64),
    Double(f64),
    Descriptor(u32),
    StringValue(StringValue<'a>),
    DirectoryPath(DirectoryPath<'a>),
    MethodSignature(MethodSignature<'a>),
    List(List<'a>),
    Dictionary(Dictionary<'a>),
    Structure(Values<'a>),
    Alternative(Alternative<'a>),
}

impl<'a> Reader<'a> {
    /// Reads a value of the requested type. A container is returned without iterating it.
    ///
    /// # Errors
    /// Any read error for the requested type.
    pub fn fetch_value(&mut self, value_type: TypeUnique<'a>) -> Result<Amount<'a>, ErrorCable> {
        match value_type.source_code() {
            b's' | b'o' | b'g' => self.fetch_text(value_type.source_code()),
            b'y' | b'q' | b'u' | b't' => self.fetch_unsigned(value_type.source_code()),
            b'n' | b'i' | b'x' => self.fetch_signed(value_type.source_code()),
            b'b' => self.read_boolean().map(Amount::Boolean),
            b'd' => self.read_double().map(Amount::Double),
            b'h' => self.read_descriptor().map(Amount::Descriptor),
            b'(' => self.read_structure(value_type).map(Amount::Structure),
            b'v' => self.read_variant().map(Amount::Alternative),
            b'a' => self.fetch_list(value_type),
            source_code => Err(ErrorCable::CodeTypeInvalid { source_code }),
        }
    }

    /// Reads a text: a string, a path or a signature.
    fn fetch_text(&mut self, source_code: u8) -> Result<Amount<'a>, ErrorCable> {
        match source_code {
            b's' => self.read_string().map(Amount::StringValue),
            b'o' => self.read_path().map(Amount::DirectoryPath),
            _ => self.read_signature().map(Amount::MethodSignature),
        }
    }

    /// Reads a number without sign.
    fn fetch_unsigned(&mut self, source_code: u8) -> Result<Amount<'a>, ErrorCable> {
        match source_code {
            b'y' => self.read_byte().map(Amount::Byte),
            b'q' => self.read_u16().map(Amount::U16),
            b'u' => self.read_u32().map(Amount::U32),
            _ => self.read_u64().map(Amount::U64),
        }
    }

    /// Reads a number with sign.
    fn fetch_signed(&mut self, source_code: u8) -> Result<Amount<'a>, ErrorCable> {
        match source_code {
            b'n' => self.read_i16().map(Amount::I16),
            b'i' => self.read_i32().map(Amount::I32),
            _ => self.read_i64().map(Amount::I64),
        }
    }

    /// Reads an array, which may be a dictionary.
    fn fetch_list(&mut self, value_type: TypeUnique<'a>) -> Result<Amount<'a>, ErrorCable> {
        if value_type.is_dictionary() {
            self.read_dictionary(value_type).map(Amount::Dictionary)
        } else {
            self.read_list(value_type).map(Amount::List)
        }
    }

    /// Reads a variant without decoding its contents, and leaves the cursor after it.
    ///
    /// # Errors
    /// An invalid signature, truncated contents, or excessive depth.
    pub fn read_variant(&mut self) -> Result<Alternative<'a>, ErrorCable> {
        let mut contents_value = self.inside()?;
        let value_type = contents_value.read_type_unique()?;
        let mut traversal = contents_value;
        traversal.bypass(value_type)?;
        self.reach(&traversal);
        Ok(Alternative {
            value_type,
            reader: contents_value,
        })
    }

    /// Reads a struct without returning its fields, and leaves the cursor after it. `value_type` is the
    /// complete struct, for example `(so)`.
    ///
    /// # Errors
    /// [`ErrorCable::TypeUnexpected`] if `value_type` is not a struct, or an error from its fields.
    pub fn read_structure(&mut self, value_type: TypeUnique<'a>) -> Result<Values<'a>, ErrorCable> {
        let data_fields = value_type.data_fields().ok_or(ErrorCable::TypeUnexpected {
            anticipated: b'(',
            source_code: value_type.source_code(),
        })?;
        let mut interior = self.inside()?;
        interior.line_up(Alignment::Eight)?;
        let mut traversal = interior;
        for field in data_fields.clone() {
            traversal.bypass(field)?;
        }
        self.reach(&traversal);
        Ok(Values::new(interior, data_fields))
    }

    /// Reads an array without looking at its elements, and leaves the cursor after it. `value_type` is
    /// the complete array, for example `as`.
    ///
    /// # Errors
    /// [`ErrorCable::TypeUnexpected`] if `value_type` is not an array, or a length out of limit or range.
    pub fn read_list(&mut self, value_type: TypeUnique<'a>) -> Result<List<'a>, ErrorCable> {
        let element = value_type.element().ok_or(ErrorCable::TypeUnexpected {
            anticipated: b'a',
            source_code: value_type.source_code(),
        })?;
        Ok(List {
            reader: self.enter_list(element)?,
            element,
            finished_operation: false,
        })
    }

    /// Reads a dictionary without looking at its entries, and leaves the cursor after it. `value_type` is
    /// the complete dictionary, for example `a{sv}`.
    ///
    /// # Errors
    /// [`ErrorCable::TypeUnexpected`] if `value_type` is not a dictionary, or a length out of limit or
    /// range.
    pub fn read_dictionary(
        &mut self,
        value_type: TypeUnique<'a>,
    ) -> Result<Dictionary<'a>, ErrorCable> {
        let error = ErrorCable::TypeUnexpected {
            anticipated: b'{',
            source_code: value_type.source_code(),
        };
        if !value_type.is_dictionary() {
            return Err(error);
        }
        let input_entry = value_type.element().ok_or(error)?;
        let mut data_fields = input_entry.data_fields().ok_or(error)?;
        let keycode = data_fields.next().ok_or(error)?;
        let value = data_fields.next().ok_or(error)?;
        Ok(Dictionary {
            reader: self.enter_list(input_entry)?.inside()?,
            keycode,
            value,
            completed_record: false,
        })
    }
}

/// Iterator over consecutive values: the fields of a struct or the body of a message.
#[derive(Clone, Debug)]
pub struct Values<'a> {
    reader: Reader<'a>,
    types: Types<'a>,
    requires_end: bool,
    completed_record: bool,
}

impl<'a> Values<'a> {
    fn new(reader: Reader<'a>, types: Types<'a>) -> Self {
        Self {
            reader,
            types,
            requires_end: false,
            completed_record: false,
        }
    }

    /// Values of a block that ends together with `screen_reader`: no bytes can remain after the last type.
    #[must_use]
    pub fn of_block(reader: Reader<'a>, signature: MethodSignature<'a>) -> Self {
        Self {
            requires_end: true,
            ..Self::new(reader, signature.types())
        }
    }

    /// Skips the next value without decoding it. When the types run out, it checks the end of the
    /// block.
    pub fn bypass(&mut self) -> Option<Result<(), ErrorCable>> {
        if self.completed_record {
            return None;
        }
        let Some(value_type) = self.types.next() else {
            return self.finalize().map(Err);
        };
        let jump = self.reader.bypass(value_type);
        self.completed_record = jump.is_err();
        Some(jump)
    }

    /// Reading and skipping require the same end, and report it only once.
    fn finalize(&mut self) -> Option<ErrorCable> {
        self.completed_record = true;
        let remaining_excess = self.reader.remaining();
        (self.requires_end && remaining_excess != 0)
            .then_some(ErrorCable::DataLeftovers { remaining_excess })
    }
}

impl<'a> Iterator for Values<'a> {
    type Item = Result<Amount<'a>, ErrorCable>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.completed_record {
            return None;
        }
        let Some(value_type) = self.types.next() else {
            return self.finalize().map(Err);
        };
        let value = self.reader.fetch_value(value_type);
        self.completed_record = value.is_err();
        Some(value)
    }
}

/// A variant: its type and its contents, still undecoded.
#[derive(Clone, Copy, Debug)]
pub struct Alternative<'a> {
    value_type: TypeUnique<'a>,
    reader: Reader<'a>,
}

impl<'a> Alternative<'a> {
    /// The type of the contents.
    #[must_use]
    pub fn value_type(&self) -> TypeUnique<'a> {
        self.value_type
    }

    /// Decodes the contents.
    ///
    /// # Errors
    /// Any read error of the contents' type.
    pub fn value(&self) -> Result<Amount<'a>, ErrorCable> {
        let mut reader = self.reader;
        reader.fetch_value(self.value_type)
    }
}

/// An array of elements that are not dictionary entries.
#[derive(Clone, Debug)]
pub struct List<'a> {
    reader: Reader<'a>,
    element: TypeUnique<'a>,
    finished_operation: bool,
}

impl List<'_> {
    /// Bytes of elements still to walk.
    #[must_use]
    pub fn bytes_remaining(&self) -> usize {
        self.reader.remaining()
    }
}

impl<'a> Iterator for List<'a> {
    type Item = Result<Amount<'a>, ErrorCable>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.finished_operation || self.reader.remaining() == 0 {
            return None;
        }
        let value = self.reader.fetch_value(self.element);
        self.finished_operation = value.is_err();
        Some(value)
    }
}

/// A dictionary: a list of key-value entries, in wire order.
#[derive(Clone, Debug)]
pub struct Dictionary<'a> {
    reader: Reader<'a>,
    keycode: TypeUnique<'a>,
    value: TypeUnique<'a>,
    completed_record: bool,
}

impl<'a> Dictionary<'a> {
    fn read_input(&mut self) -> Result<(Amount<'a>, Amount<'a>), ErrorCable> {
        self.reader.line_up(Alignment::Eight)?;
        let keycode = self.reader.fetch_value(self.keycode)?;
        let value = self.reader.fetch_value(self.value)?;
        Ok((keycode, value))
    }
}

impl<'a> Iterator for Dictionary<'a> {
    type Item = Result<(Amount<'a>, Amount<'a>), ErrorCable>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.completed_record || self.reader.remaining() == 0 {
            return None;
        }
        let input_entry = self.read_input();
        self.completed_record = input_entry.is_err();
        Some(input_entry)
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;
    use crate::order::OrderBytes;

    fn value_type(signature: &str) -> TypeUnique<'_> {
        TypeUnique::new(signature.as_bytes()).unwrap()
    }

    fn compact_object(project_data: &[u8]) -> Reader<'_> {
        Reader::new(project_data, OrderBytes::Small)
    }

    fn u32_of(amount: Result<Amount<'_>, ErrorCable>) -> u32 {
        match amount {
            Ok(Amount::U32(number)) => number,
            other_item => panic!("se esperaba un u32: {other_item:?}"),
        }
    }

    #[test]
    fn specification_example_list() {
        // Array of a single t = 5 in big-endian order, with padding that does not count toward the
        // length.
        let project_data = [0, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 5];
        let mut reader = Reader::new(&project_data, OrderBytes::Large);
        let mut listing = reader.read_list(value_type("at")).unwrap();
        assert_eq!(listing.bytes_remaining(), 8);
        assert!(matches!(listing.next(), Some(Ok(Amount::U64(5)))));
        assert!(listing.next().is_none());
        assert_eq!(reader.remaining(), 0);
    }

    #[test]
    fn specification_example_variant() {
        let project_data = [
            0x01, b't', 0x00, // firma
            0, 0, 0, 0, 0, // padding up to 8
            0, 0, 0, 0, 0, 0, 0, 5, // valor
        ];
        let mut reader = Reader::new(&project_data, OrderBytes::Large);
        let variant = reader.read_variant().unwrap();
        assert_eq!(variant.value_type().bytes(), b"t");
        assert!(matches!(variant.value(), Ok(Amount::U64(5))));
        assert_eq!(reader.remaining(), 0);
    }

    #[test]
    fn empty_list_still_includes_padding() {
        let project_data = [0, 0, 0, 0, 0, 0, 0, 0];
        let mut reader = compact_object(&project_data);
        let mut listing = reader.read_list(value_type("at")).unwrap();
        assert!(listing.next().is_none());
        assert_eq!(reader.item_position(), 8);
    }

    #[test]
    fn traverses_integer_list() {
        let project_data = [8, 0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0];
        let input_values: Vec<u32> = compact_object(&project_data)
            .read_list(value_type("au"))
            .unwrap()
            .map(u32_of)
            .collect();
        assert_eq!(input_values, [1, 2]);
    }

    #[test]
    fn item_truncated_by_list_length_fails() {
        // The length says 6: the second u32 does not fit, even though the buffer continues.
        let project_data = [6, 0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0];
        let mut listing = compact_object(&project_data)
            .read_list(value_type("au"))
            .unwrap();
        assert!(listing.next().unwrap().is_ok());
        assert!(matches!(
            listing.next(),
            Some(Err(ErrorCable::OutsideOfRange { .. }))
        ));
        assert!(listing.next().is_none());
    }

    #[test]
    fn list_respects_64_mib_limit() {
        let limit = u32::try_from(crate::LONG_MAXIMUM_LIST).unwrap();
        let project_data = (limit + 1).to_le_bytes();
        assert_eq!(
            compact_object(&project_data)
                .read_list(value_type("ay"))
                .unwrap_err(),
            ErrorCable::ListTooMuchLong {
                length: crate::LONG_MAXIMUM_LIST + 1
            }
        );
    }

    #[test]
    fn list_length_beyond_buffer_is_rejected() {
        let project_data = [100, 0, 0, 0, 1];
        assert!(matches!(
            compact_object(&project_data).read_list(value_type("ay")),
            Err(ErrorCable::OutsideOfRange { .. })
        ));
    }

    #[test]
    fn structure_traversal_leaves_cursor_after_structure() {
        let project_data = [
            1, 0, 0, 0, b'a', 0, 0, 0, // s
            7, 0, 0, 0, // u
            9, // y, after the structure
        ];
        let mut reader = compact_object(&project_data);
        let mut data_fields = reader.read_structure(value_type("(su)")).unwrap();
        assert_eq!(reader.item_position(), 12);
        assert_eq!(reader.read_byte(), Ok(9));
        match data_fields.next() {
            Some(Ok(Amount::StringValue(string))) => assert_eq!(string.text(), Ok("a")),
            other_item => panic!("{other_item:?}"),
        }
        assert_eq!(u32_of(data_fields.next().unwrap()), 7);
        assert!(data_fields.next().is_none());
    }

    #[test]
    fn structure_aligns_to_8_even_when_fields_do_not_require_it() {
        let project_data = [1, 0, 0, 0, 0, 0, 0, 0, 2];
        let mut reader = compact_object(&project_data);
        reader.read_byte().unwrap();
        let mut data_fields = reader.read_structure(value_type("(y)")).unwrap();
        assert!(matches!(data_fields.next(), Some(Ok(Amount::Byte(2)))));
    }

    #[test]
    fn traverses_text_to_variant_dictionary() {
        let project_data = [
            26, 0, 0, 0, 0, 0, 0, 0, // length and padding of the list
            1, 0, 0, 0, b'a', 0, // clave a
            1, b'u', 0, 0, 0, 0, // variant u, with padding up to 4
            5, 0, 0, 0, // valor
            1, 0, 0, 0, b'b', 0, // clave b
            1, b'y', 0, 6, // variant y
        ];
        let mut reader = compact_object(&project_data);
        let mut dictionary = reader.read_dictionary(value_type("a{sv}")).unwrap();
        let (keycode, value) = dictionary.next().unwrap().unwrap();
        assert!(matches!(keycode, Amount::StringValue(c) if c.bytes() == b"a"));
        let Amount::Alternative(variant) = value else {
            panic!("se esperaba una variante");
        };
        assert_eq!(u32_of(variant.value()), 5);
        let (keycode, value) = dictionary.next().unwrap().unwrap();
        assert!(matches!(keycode, Amount::StringValue(c) if c.bytes() == b"b"));
        let Amount::Alternative(variant) = value else {
            panic!("se esperaba una variante");
        };
        assert!(matches!(variant.value(), Ok(Amount::Byte(6))));
        assert!(dictionary.next().is_none());
        assert_eq!(reader.remaining(), 0);
    }

    #[test]
    fn value_reader_selects_dictionary_or_list_by_type() {
        let project_data = [0_u8; 8];
        assert!(matches!(
            compact_object(&project_data).fetch_value(value_type("a{ss}")),
            Ok(Amount::Dictionary(_))
        ));
        assert!(matches!(
            compact_object(&project_data).fetch_value(value_type("a(ss)")),
            Ok(Amount::List(_))
        ));
    }

    #[test]
    fn requesting_container_with_wrong_type_is_an_error() {
        let project_data = [0_u8; 8];
        assert_eq!(
            compact_object(&project_data)
                .read_list(value_type("i"))
                .unwrap_err(),
            ErrorCable::TypeUnexpected {
                anticipated: b'a',
                source_code: b'i'
            }
        );
        assert!(
            compact_object(&project_data)
                .read_structure(value_type("i"))
                .is_err()
        );
        assert!(
            compact_object(&project_data)
                .read_dictionary(value_type("as"))
                .is_err()
        );
    }

    #[test]
    fn dictionary_rejects_lists_of_structures_before_reading() {
        // These signatures are valid, but none of them represents dictionary entries.
        for signature in ["a(uu)", "a(uuu)", "a(vu)"] {
            let mut reader = compact_object(&[0_u8; 8]);
            assert_eq!(
                reader.read_dictionary(value_type(signature)).unwrap_err(),
                ErrorCable::TypeUnexpected {
                    anticipated: b'{',
                    source_code: b'a',
                }
            );
            assert_eq!(reader.item_position(), 0);
        }
    }

    #[test]
    fn variant_with_two_types_is_rejected() {
        let project_data = [2, b'i', b'i', 0, 0, 0, 0, 0, 0, 0, 0, 0];
        assert_eq!(
            compact_object(&project_data).read_variant().unwrap_err(),
            ErrorCable::SignatureNoUnitary { quantity: 2 }
        );
    }

    #[test]
    fn block_with_extra_bytes_fails_at_end() {
        let project_data = [1, 0, 0, 0, 9];
        let signature = MethodSignature::new(b"u").unwrap();
        let mut input_values = Values::of_block(compact_object(&project_data), signature);
        assert!(input_values.next().unwrap().is_ok());
        assert_eq!(
            input_values.next().unwrap().unwrap_err(),
            ErrorCable::DataLeftovers {
                remaining_excess: 1
            }
        );
        assert!(input_values.next().is_none());
    }

    #[test]
    fn exact_block_ends_cleanly() {
        let project_data = [1, 0, 0, 0];
        let signature = MethodSignature::new(b"u").unwrap();
        let mut input_values = Values::of_block(compact_object(&project_data), signature);
        assert!(input_values.next().unwrap().is_ok());
        assert!(input_values.next().is_none());
    }

    #[test]
    fn skipping_block_rejects_trailing_bytes() {
        for signature in [
            MethodSignature::EMPTIES,
            MethodSignature::new(b"u").unwrap(),
        ] {
            let project_data = [1, 0, 0, 0, 9];
            let mut input_values = Values::of_block(compact_object(&project_data), signature);
            if !signature.is_empties() {
                assert_eq!(input_values.bypass(), Some(Ok(())));
            }
            let remaining_excess = if signature.is_empties() { 5 } else { 1 };
            assert_eq!(
                input_values.bypass(),
                Some(Err(ErrorCable::DataLeftovers { remaining_excess }))
            );
            assert!(input_values.bypass().is_none());
            assert!(input_values.next().is_none());
        }
    }

    #[test]
    fn skipping_exact_block_ends_cleanly() {
        let project_data = [1, 0, 0, 0];
        let mut input_values = Values::of_block(
            compact_object(&project_data),
            MethodSignature::new(b"u").unwrap(),
        );
        assert_eq!(input_values.bypass(), Some(Ok(())));
        assert!(input_values.bypass().is_none());
        assert!(input_values.next().is_none());
    }

    /// `levels` variants nested within each other, with a byte in the center.
    fn variants_nested(levels: usize) -> Vec<u8> {
        let mut project_data = b"\x01v\0".repeat(levels.saturating_sub(1));
        project_data.extend_from_slice(b"\x01y\0\x07");
        project_data
    }

    #[test]
    fn accepts_64_nested_variants() {
        let project_data = variants_nested(64);
        assert!(compact_object(&project_data).read_variant().is_ok());
    }

    #[test]
    fn rejects_65_nested_variants_without_stack_overflow() {
        let project_data = variants_nested(65);
        assert_eq!(
            compact_object(&project_data).read_variant().unwrap_err(),
            ErrorCable::DepthTotalExceeded
        );
        let enormous = variants_nested(1_000_000);
        assert_eq!(
            compact_object(&enormous).read_variant().unwrap_err(),
            ErrorCable::DepthTotalExceeded
        );
    }

    #[test]
    fn variants_contribute_to_container_depth() {
        // The list is one container more, and what is inside it goes on with the same count.
        for (levels, expected) in [(63, Ok(())), (64, Err(ErrorCable::DepthTotalExceeded))] {
            let variants = variants_nested(levels);
            let mut project_data = u32::try_from(variants.len())
                .unwrap()
                .to_le_bytes()
                .to_vec();
            project_data.extend_from_slice(&variants);
            let mut reader = compact_object(&project_data);
            let mut items = reader.read_list(TypeUnique::new(b"av").unwrap()).unwrap();
            assert_eq!(items.next().unwrap().map(|_| ()), expected, "{levels}");
        }
    }

    #[test]
    fn iterators_stop_after_error() {
        let project_data = [8, 0, 0, 0, 2, 0, 0, 0, 2, 0, 0, 0];
        let mut listing = compact_object(&project_data)
            .read_list(value_type("ab"))
            .unwrap();
        assert_eq!(
            listing.next().unwrap().unwrap_err(),
            ErrorCable::BooleanInvalid { input_value: 2 }
        );
        assert!(listing.next().is_none());
    }
}
