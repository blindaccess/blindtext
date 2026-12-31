//! Skipping values by signature, without decoding them.
//!
//! Skipping checks what is needed not to lose position: ranges, padding, final NUL, array limits
//! and depth. It does not validate the contents: booleans, paths and UTF-8 are left unchecked, and
//! an array is crossed by its length without entering it, so it costs the same with one element as
//! with a million.

use crate::alignment::Alignment;
use crate::faults::ErrorCable;
use crate::screen_reader::Reader;
use crate::signature::{MethodSignature, TypeUnique};

/// Alignment and length of the types that always take the same.
const fn fixed_size(source_code: u8) -> Option<(Alignment, usize)> {
    match source_code {
        b'y' => Some((Alignment::One, 1)),
        b'n' | b'q' => Some((Alignment::Two, 2)),
        b'b' | b'i' | b'u' | b'h' => Some((Alignment::Four, 4)),
        b'x' | b't' | b'd' => Some((Alignment::Eight, 8)),
        _ => None,
    }
}

impl<'a> Reader<'a> {
    /// Skips a value of the requested type.
    ///
    /// # Errors
    /// [`ErrorCable::OutsideOfRange`], padding with garbage, a string without a NUL, an array over
    /// the limit, an invalid variant signature, or excessive depth.
    pub fn bypass(&mut self, value_type: TypeUnique<'a>) -> Result<(), ErrorCable> {
        let source_code = value_type.source_code();
        if let Some((alignment, length)) = fixed_size(source_code) {
            return self.skip_fixed(alignment, length);
        }
        match source_code {
            b's' | b'o' => self.read_text_with_long_u32().map(|_| ()),
            b'g' => {
                let length = self.read_byte()?;
                self.extract_text(usize::from(length)).map(|_| ())
            }
            b'a' => {
                let element = value_type
                    .element()
                    .ok_or(ErrorCable::SignatureIncomplete)?;
                self.enter_list(element).map(|_| ())
            }
            b'(' => self.skip_structure(value_type),
            b'v' => self.skip_variant(),
            source_code => Err(ErrorCable::CodeTypeInvalid { source_code }),
        }
    }

    /// Skips all values of a signature.
    ///
    /// # Errors
    /// The same as [`Reader::bypass`].
    pub fn skip_signature(&mut self, signature: MethodSignature<'a>) -> Result<(), ErrorCable> {
        signature
            .types()
            .try_for_each(|value_type| self.bypass(value_type))
    }

    fn skip_fixed(&mut self, alignment: Alignment, length: usize) -> Result<(), ErrorCable> {
        self.line_up(alignment)?;
        self.record(length).map(|_| ())
    }

    fn skip_structure(&mut self, value_type: TypeUnique<'a>) -> Result<(), ErrorCable> {
        let data_fields = value_type
            .data_fields()
            .ok_or(ErrorCable::SignatureIncomplete)?;
        let mut interior = self.inside()?;
        interior.line_up(Alignment::Eight)?;
        // Recursion has a limit: `inside` fails when going past 64 levels.
        for data_field in data_fields {
            interior.bypass(data_field)?;
        }
        self.reach(&interior);
        Ok(())
    }

    fn skip_variant(&mut self) -> Result<(), ErrorCable> {
        let mut interior = self.inside()?;
        let value_type = interior.read_type_unique()?;
        interior.bypass(value_type)?;
        self.reach(&interior);
        Ok(())
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;
    use crate::input_value::Values;
    use crate::order::OrderBytes;

    fn value_type(spoken_text: &str) -> TypeUnique<'_> {
        TypeUnique::new(spoken_text.as_bytes()).unwrap()
    }

    fn compact_object(project_data: &[u8]) -> Reader<'_> {
        Reader::new(project_data, OrderBytes::Small)
    }

    /// Position after skipping `value_type` from the start of `project_data`.
    fn end_point(project_data: &[u8], type_text: &str) -> Result<usize, ErrorCable> {
        let mut reader = compact_object(project_data);
        reader.bypass(value_type(type_text))?;
        Ok(reader.item_position())
    }

    #[test]
    fn skips_fixed_width_types_with_alignment() {
        let project_data = [0_u8; 32];
        let mut reader = compact_object(&project_data);
        reader.bypass(value_type("y")).unwrap();
        assert_eq!(reader.item_position(), 1);
        reader.bypass(value_type("n")).unwrap();
        assert_eq!(reader.item_position(), 4);
        reader.bypass(value_type("t")).unwrap();
        assert_eq!(reader.item_position(), 16);
        reader.bypass(value_type("h")).unwrap();
        assert_eq!(reader.item_position(), 20);
    }

    #[test]
    fn skips_data_that_would_fail_decoding() {
        // Invalid boolean.
        assert_eq!(end_point(&[2, 0, 0, 0], "b"), Ok(4));
        // Invalid UTF-8.
        assert_eq!(end_point(&[1, 0, 0, 0, 0xff, 0], "s"), Ok(6));
        // Invalid path.
        assert_eq!(end_point(&[1, 0, 0, 0, b'x', 0], "o"), Ok(6));
        // Invalid signature.
        assert_eq!(end_point(&[1, b'!', 0], "g"), Ok(3));
    }

    #[test]
    fn counts_list_items_without_inspecting_contents() {
        // The elements would be strings with absurd lengths: if it fit, it would fail.
        let mut project_data = vec![16, 0, 0, 0];
        project_data.extend_from_slice(&[0xff; 16]);
        assert_eq!(end_point(&project_data, "as"), Ok(20));
    }

    #[test]
    fn skips_list_with_element_padding() {
        let project_data = [8, 0, 0, 0, 0, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8];
        assert_eq!(end_point(&project_data, "at"), Ok(16));
        assert_eq!(end_point(&project_data, "a(tt)"), Ok(16));
    }

    #[test]
    fn skips_structure_field_by_field() {
        let project_data = [
            1, 0, 0, 0, b'a', 0, 0, 0, // s
            7, 0, 0, 0, 0, 0, 0, 0, // u and padding of the t
            9, 0, 0, 0, 0, 0, 0, 0, // t
        ];
        assert_eq!(end_point(&project_data, "(sut)"), Ok(24));
    }

    #[test]
    fn skips_variant_using_its_declared_type() {
        let project_data = [1, b'u', 0, 0, 5, 0, 0, 0];
        assert_eq!(end_point(&project_data, "v"), Ok(8));
    }

    #[test]
    fn checks_required_data_to_avoid_getting_lost() {
        assert!(matches!(
            end_point(&[9, 0, 0, 0, b'a', 0], "s"),
            Err(ErrorCable::OutsideOfRange { .. })
        ));
        assert_eq!(
            end_point(&[1, 0, 0, 0, b'a', b'b'], "s"),
            Err(ErrorCable::StringWithoutNul { item_position: 5 })
        );
        assert_eq!(
            end_point(&[2, b'a', b'a', 0], "v"),
            Err(ErrorCable::SignatureIncomplete)
        );
        let limit = u32::try_from(crate::LONG_MAXIMUM_LIST).unwrap() + 1;
        assert!(matches!(
            end_point(&limit.to_le_bytes(), "ay"),
            Err(ErrorCable::ListTooMuchLong { .. })
        ));
        // Padding with garbage before a u32.
        let mut reader = compact_object(&[1, 9, 0, 0, 0, 0, 0, 0]);
        reader.bypass(value_type("y")).unwrap();
        assert_eq!(
            reader.bypass(value_type("u")),
            Err(ErrorCable::PaddingNoNull { item_position: 1 })
        );
    }

    #[test]
    fn jump_respects_depth_limit() {
        let mut project_data = b"\x01v\0".repeat(100_000);
        project_data.extend_from_slice(b"\x01y\0\x07");
        assert_eq!(
            end_point(&project_data, "v"),
            Err(ErrorCable::DepthTotalExceeded)
        );
    }

    #[test]
    fn skips_entire_signature() {
        let project_data = [
            1, 0, 0, 0, b'a', 0, 0, 0, // s
            2, 0, 0, 0, // i
            3, 0, 0, 0, // i
            1, b'y', 0, 4, // v
        ];
        let signature = MethodSignature::new(b"siiv").unwrap();
        let mut reader = compact_object(&project_data);
        reader.skip_signature(signature).unwrap();
        assert_eq!(reader.remaining(), 0);
    }

    #[test]
    fn skips_within_value_traversal() {
        let project_data = [
            1, 0, 0, 0, 0xff, 0, 0, 0, // s with invalid utf-8
            7, 0, 0, 0, // u
        ];
        let signature = MethodSignature::new(b"su").unwrap();
        let mut input_values = Values::of_block(compact_object(&project_data), signature);
        assert_eq!(input_values.bypass(), Some(Ok(())));
        assert!(matches!(
            input_values.next(),
            Some(Ok(crate::Amount::U32(7)))
        ));
        assert!(input_values.next().is_none());
        assert_eq!(input_values.bypass(), None);
    }

    #[test]
    fn reading_variant_does_not_decode_its_contents() {
        // Invalid boolean inside: reading the variant passes, and it fails only when the value is
        // requested.
        let project_data = [1, b'b', 0, 0, 2, 0, 0, 0];
        let mut reader = compact_object(&project_data);
        let variant = reader.read_variant().unwrap();
        assert_eq!(reader.remaining(), 0);
        assert_eq!(
            variant.input_value().unwrap_err(),
            ErrorCable::BooleanInvalid { input_value: 2 }
        );
    }
}
