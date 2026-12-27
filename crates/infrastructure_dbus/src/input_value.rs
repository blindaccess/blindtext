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
        Ok(match value_type.source_code() {
            b'y' => Amount::Byte(self.read_byte()?),
            b'b' => Amount::Boolean(self.read_boolean()?),
            b'n' => Amount::I16(self.read_i16()?),
            b'q' => Amount::U16(self.read_u16()?),
            b'i' => Amount::I32(self.read_i32()?),
            b'u' => Amount::U32(self.read_u32()?),
            b'x' => Amount::I64(self.read_i64()?),
            b't' => Amount::U64(self.read_u64()?),
            b'd' => Amount::Double(self.read_double()?),
            b'h' => Amount::Descriptor(self.read_descriptor()?),
            b's' => Amount::StringValue(self.read_string()?),
            b'o' => Amount::DirectoryPath(self.read_path()?),
            b'g' => Amount::MethodSignature(self.read_signature()?),
            b'v' => Amount::Alternative(self.read_variant()?),
            b'(' => Amount::Structure(self.read_structure(value_type)?),
            b'a' if value_type.is_dictionary() => {
                Amount::Dictionary(self.read_dictionary(value_type)?)
            }
            b'a' => Amount::List(self.read_list(value_type)?),
            source_code => return Err(ErrorCable::CodeTypeInvalid { source_code }),
        })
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

    /// Reads a struct without returning its fields, and leaves the cursor after it. `tipo` is the
    /// complete struct, for example `(so)`.
    ///
    /// # Errors
    /// [`ErrorCable::TipoInesperado`] if `tipo` is not a struct, or an error from its fields.
    pub fn read_structure(&mut self, value_type: TypeUnique<'a>) -> Result<Values<'a>, ErrorCable> {
        let data_fields = value_type.data_fields().ok_or(ErrorCable::TypeUnexpected {
            anticipated: b'(',
            source_code: value_type.source_code(),
        })?;
        let mut interior = self.inside()?;
        interior.line_up(Alignment::Eight)?;
        let mut traversal = interior;
        for data_field in data_fields.clone() {
            traversal.bypass(data_field)?;
        }
        self.reach(&traversal);
        Ok(Values::new_entries(interior, data_fields))
    }

    /// Reads an array without looking at its elements, and leaves the cursor after it. `tipo` is
    /// the complete array, for example `as`.
    ///
    /// # Errors
    /// [`ErrorCable::TipoInesperado`] if `tipo` is not an array, or a length out of limit or range.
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

    /// Reads a dictionary without looking at its entries, and leaves the cursor after it. `tipo` is
    /// the complete dictionary, for example `a{sv}`.
    ///
    /// # Errors
    /// [`ErrorCable::TipoInesperado`] if `tipo` is not a dictionary, or a length out of limit or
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
        let input_value = data_fields.next().ok_or(error)?;
        Ok(Dictionary {
            reader: self.enter_list(input_entry)?.inside()?,
            keycode,
            input_value,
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
    fn new_entries(reader: Reader<'a>, types: Types<'a>) -> Self {
        Self {
            reader,
            types,
            requires_end: false,
            completed_record: false,
        }
    }

    /// Values of a block that ends together with `lector`: no bytes can remain after the last type.
    #[must_use]
    pub fn of_block(reader: Reader<'a>, signature: MethodSignature<'a>) -> Self {
        Self {
            requires_end: true,
            ..Self::new_entries(reader, signature.types())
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
        let input_value = self.reader.fetch_value(value_type);
        self.completed_record = input_value.is_err();
        Some(input_value)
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
    pub fn input_value(&self) -> Result<Amount<'a>, ErrorCable> {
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
        let input_value = self.reader.fetch_value(self.element);
        self.finished_operation = input_value.is_err();
        Some(input_value)
    }
}

/// A dictionary: a list of key-value entries, in wire order.
#[derive(Clone, Debug)]
pub struct Dictionary<'a> {
    reader: Reader<'a>,
    keycode: TypeUnique<'a>,
    input_value: TypeUnique<'a>,
    completed_record: bool,
}

impl<'a> Dictionary<'a> {
    fn read_input(&mut self) -> Result<(Amount<'a>, Amount<'a>), ErrorCable> {
        self.reader.line_up(Alignment::Eight)?;
        let keycode = self.reader.fetch_value(self.keycode)?;
        let input_value = self.reader.fetch_value(self.input_value)?;
        Ok((keycode, input_value))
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

    fn value_type(spoken_text: &str) -> TypeUnique<'_> {
        TypeUnique::new_item(spoken_text.as_bytes()).unwrap()
    }

    fn compact_object(project_data: &[u8]) -> Reader<'_> {
        Reader::new_item(project_data, OrderBytes::Small)
    }

    fn u32_de(input_value: Result<Amount<'_>, ErrorCable>) -> u32 {
        match input_value {
            Ok(Amount::U32(number)) => number,
            other_item => panic!("se esperaba un u32: {other_item:?}"),
        }
    }

    #[test]
    fn specification_example_list() {
        // Array of a single t = 5 in big-endian order, with padding that does not count toward the
        // length.
        let project_data = [0, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 5];
        let mut reader = Reader::new_item(&project_data, OrderBytes::Large);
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
            0, 0, 0, 0, 0, // relleno hasta 8
            0, 0, 0, 0, 0, 0, 0, 5, // valor
        ];
        let mut reader = Reader::new_item(&project_data, OrderBytes::Large);
        let variant = reader.read_variant().unwrap();
        assert_eq!(variant.value_type().bytes(), b"t");
        assert!(matches!(variant.input_value(), Ok(Amount::U64(5))));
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
            .map(u32_de)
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
            9, // y, después de la estructura
        ];
        let mut reader = compact_object(&project_data);
        let mut data_fields = reader.read_structure(value_type("(su)")).unwrap();
        assert_eq!(reader.item_position(), 12);
        assert_eq!(reader.read_byte(), Ok(9));
        match data_fields.next() {
            Some(Ok(Amount::StringValue(string))) => assert_eq!(string.spoken_text(), Ok("a")),
            other_item => panic!("{other_item:?}"),
        }
        assert_eq!(u32_de(data_fields.next().unwrap()), 7);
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
            26, 0, 0, 0, 0, 0, 0, 0, // largo y relleno de la lista
            1, 0, 0, 0, b'a', 0, // clave a
            1, b'u', 0, 0, 0, 0, // variante u, con relleno hasta 4
            5, 0, 0, 0, // valor
            1, 0, 0, 0, b'b', 0, // clave b
            1, b'y', 0, 6, // variante y
        ];
        let mut reader = compact_object(&project_data);
        let mut dictionary = reader.read_dictionary(value_type("a{sv}")).unwrap();
        let (keycode, input_value) = dictionary.next().unwrap().unwrap();
        assert!(matches!(keycode, Amount::StringValue(c) if c.bytes() == b"a"));
        let Amount::Alternative(variant) = input_value else {
            panic!("se esperaba una variante");
        };
        assert_eq!(u32_de(variant.input_value()), 5);
        let (keycode, input_value) = dictionary.next().unwrap().unwrap();
        assert!(matches!(keycode, Amount::StringValue(c) if c.bytes() == b"b"));
        let Amount::Alternative(variant) = input_value else {
            panic!("se esperaba una variante");
        };
        assert!(matches!(variant.input_value(), Ok(Amount::Byte(6))));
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
        let signature = MethodSignature::new_instance(b"u").unwrap();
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
        let signature = MethodSignature::new_instance(b"u").unwrap();
        let mut input_values = Values::of_block(compact_object(&project_data), signature);
        assert!(input_values.next().unwrap().is_ok());
        assert!(input_values.next().is_none());
    }

    #[test]
    fn skipping_block_rejects_trailing_bytes() {
        for signature in [
            MethodSignature::EMPTIES,
            MethodSignature::new_instance(b"u").unwrap(),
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
            MethodSignature::new_instance(b"u").unwrap(),
        );
        assert_eq!(input_values.bypass(), Some(Ok(())));
        assert!(input_values.bypass().is_none());
        assert!(input_values.next().is_none());
    }

    /// `niveles` variants nested within each other, with a byte in the center.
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
        // Array of arrays with a variant at the bottom: the counter does not reset.
        let mut reader = compact_object(&[]);
        for _ in 0..64 {
            reader = reader.inside().unwrap();
        }
        assert_eq!(reader.inside().unwrap_err(), ErrorCable::DepthTotalExceeded);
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
