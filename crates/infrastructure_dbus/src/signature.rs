//! Type signatures: validation without reserving memory, and a walk by complete type.

use crate::alignment::Alignment;
use crate::faults::ErrorCable;

/// Cap on the length of a signature, in bytes.
pub const LONG_MAXIMUM_SIGNATURE: usize = 255;
/// Cap on nested lists in a signature.
pub const DEPTH_MAXIMUM_LISTS: u8 = 32;
/// Cap on nested structures in a signature.
pub const DEPTH_MAXIMUM_STRUCTURES: u8 = 32;
/// Cap on nested containers, also across variants.
pub const DEPTH_MAXIMUM_TOTAL: u8 = 64;

/// A signature already validated, borrowed from the input buffer or from a constant.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct MethodSignature<'a> {
    bytes: &'a [u8],
}

impl<'a> MethodSignature<'a> {
    /// The empty signature: zero types.
    pub const EMPTIES: MethodSignature<'static> = MethodSignature { bytes: b"" };

    /// Validates `bytes` as a list of complete types.
    ///
    /// # Errors
    /// The [`ErrorCable`] variant that describes the first rule violated.
    pub fn new_instance(bytes: &'a [u8]) -> Result<Self, ErrorCable> {
        count_types(bytes)?;
        Ok(Self { bytes })
    }

    /// The raw signature, without the final null.
    #[must_use]
    pub fn bytes(self) -> &'a [u8] {
        self.bytes
    }

    /// The signature as text.
    #[must_use]
    pub fn spoken_text(self) -> &'a str {
        // A valid signature is pure ASCII, so the default value is never used.
        core::str::from_utf8(self.bytes).unwrap_or_default()
    }

    #[must_use]
    pub fn is_empties(self) -> bool {
        self.bytes.is_empty()
    }

    /// Walks the complete types of the signature.
    #[must_use]
    pub fn types(self) -> Types<'a> {
        Types {
            leftovers_state: self.bytes,
        }
    }
}

/// A single complete type within a valid signature.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct TypeUnique<'a> {
    bytes: &'a [u8],
}

impl<'a> TypeUnique<'a> {
    /// Element of the header's list of fields.
    pub(crate) const FIELD_HEADER: TypeUnique<'static> = TypeUnique { bytes: b"(yv)" };

    /// Validates `bytes` as exactly one complete type, as a variant requires.
    ///
    /// # Errors
    /// The signature rule violated, or [`ErrorCable::FirmaNoUnitaria`] if there is not a single
    /// type.
    pub fn new_item(bytes: &'a [u8]) -> Result<Self, ErrorCable> {
        match count_types(bytes)? {
            1 => Ok(Self { bytes }),
            quantity => Err(ErrorCable::SignatureNoUnitary { quantity }),
        }
    }

    /// The raw type, for example `a{sv}`.
    #[must_use]
    pub fn bytes(self) -> &'a [u8] {
        self.bytes
    }

    /// First code of the type, for example `a` in `a{sv}`.
    #[must_use]
    pub fn source_code(self) -> u8 {
        self.bytes.first().copied().unwrap_or(0)
    }

    /// Alignment of the value of this type.
    #[must_use]
    pub fn alignment(self) -> Alignment {
        Alignment::of_code(self.source_code())
    }

    /// `true` if the type is a list whose elements are dictionary entries.
    #[must_use]
    pub fn is_dictionary(self) -> bool {
        self.bytes.starts_with(b"a{")
    }

    /// Type of the elements, if the type is a list.
    #[must_use]
    pub fn element(self) -> Option<TypeUnique<'a>> {
        match self.bytes.split_first() {
            Some((b'a', remainder)) => Some(TypeUnique { bytes: remainder }),
            _ => None,
        }
    }

    /// Types of the fields, if the type is a structure or a dictionary entry.
    #[must_use]
    pub fn data_fields(self) -> Option<Types<'a>> {
        match self.bytes.split_first() {
            Some((b'(' | b'{', remainder)) => {
                let (_, data_fields) = remainder.split_last()?;
                Some(Types {
                    leftovers_state: data_fields,
                })
            }
            _ => None,
        }
    }
}

/// Iterator over the consecutive complete types of a valid signature.
#[derive(Clone, Debug)]
pub struct Types<'a> {
    leftovers_state: &'a [u8],
}

impl<'a> Iterator for Types<'a> {
    type Item = TypeUnique<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        let (value_type, leftovers_state) = self
            .leftovers_state
            .split_at_checked(long_first_type(self.leftovers_state))?;
        self.leftovers_state = leftovers_state;
        (!value_type.is_empty()).then_some(TypeUnique { bytes: value_type })
    }
}

/// Length of the first complete type of a valid signature.
fn long_first_type(signature: &[u8]) -> usize {
    let mut open_values = 0_usize;
    for (item_position, source_code) in signature.iter().enumerate() {
        match source_code {
            b'a' => continue,
            b'(' | b'{' => open_values = open_values.saturating_add(1),
            b')' | b'}' => open_values = open_values.saturating_sub(1),
            _ => {}
        }
        if open_values == 0 {
            return item_position.saturating_add(1);
        }
    }
    signature.len()
}

/// `true` if `codigo` is a basic type, the only kind that can be a dictionary key.
const fn is_basic(source_code: u8) -> bool {
    matches!(
        source_code,
        b'y' | b'b' | b'n' | b'q' | b'i' | b'u' | b'x' | b't' | b'd' | b'h' | b's' | b'o' | b'g'
    )
}

/// Container open during validation.
#[derive(Clone, Copy)]
enum Border {
    List,
    Structure { data_fields: u8 },
    Input { data_fields: u8 },
}

/// Fixed stack of open containers. With it, validation neither reserves memory nor recurses.
struct Stack {
    frames: [Border; DEPTH_MAXIMUM_TOTAL as usize],
    limit: usize,
    lists: u8,
    structures: u8,
}

impl Stack {
    fn new_instance() -> Self {
        Self {
            frames: [Border::List; DEPTH_MAXIMUM_TOTAL as usize],
            limit: 0,
            lists: 0,
            structures: 0,
        }
    }

    fn stack_items(&mut self, window_frame: Border) -> Result<(), ErrorCable> {
        let grid_cell = self
            .frames
            .get_mut(self.limit)
            .ok_or(ErrorCable::DepthTotalExceeded)?;
        *grid_cell = window_frame;
        self.limit = self.limit.saturating_add(1);
        match window_frame {
            Border::List => {
                self.lists = self.lists.saturating_add(1);
                if self.lists > DEPTH_MAXIMUM_LISTS {
                    return Err(ErrorCable::DepthListsExceeded);
                }
            }
            Border::Structure { .. } => {
                self.structures = self.structures.saturating_add(1);
                if self.structures > DEPTH_MAXIMUM_STRUCTURES {
                    return Err(ErrorCable::DepthStructuresExceeded);
                }
            }
            Border::Input { .. } => {}
        }
        Ok(())
    }

    fn remove_top(&mut self) {
        match self.top() {
            Some(Border::List) => self.lists = self.lists.saturating_sub(1),
            Some(Border::Structure { .. }) => {
                self.structures = self.structures.saturating_sub(1);
            }
            Some(Border::Input { .. }) | None => {}
        }
        self.limit = self.limit.saturating_sub(1);
    }

    fn top(&self) -> Option<Border> {
        self.frames.get(self.limit.checked_sub(1)?).copied()
    }

    fn top_mut(&mut self) -> Option<&mut Border> {
        self.frames.get_mut(self.limit.checked_sub(1)?)
    }

    fn close_container(&mut self, close_out: u8) -> Result<bool, ErrorCable> {
        match (close_out, self.top()) {
            (b')', Some(Border::Structure { data_fields: 0 })) => Err(ErrorCable::StructureEmpties),
            (b'}', Some(Border::Input { data_fields: 0 | 1 })) => {
                Err(ErrorCable::InputWithFieldsInvalid)
            }
            (b')', Some(Border::Structure { .. })) | (b'}', Some(Border::Input { .. })) => {
                self.remove_top();
                self.complete_type(false)
            }
            _ => Err(ErrorCable::ShutdownUnexpected {
                source_code: close_out,
            }),
        }
    }

    /// Notes that a complete type has ended. Returns `true` if it was at the top level.
    fn complete_type(&mut self, basic: bool) -> Result<bool, ErrorCable> {
        let mut basic = basic;
        while let Some(Border::List) = self.top() {
            // The element ended the list, and a list is never basic.
            self.remove_top();
            basic = false;
        }
        match self.top_mut() {
            Some(Border::Input { data_fields: 0 }) if !basic => Err(ErrorCable::KeyNoBasic),
            Some(Border::Input { data_fields: 2.. }) => Err(ErrorCable::InputWithFieldsInvalid),
            Some(Border::Structure { data_fields } | Border::Input { data_fields }) => {
                *data_fields = data_fields.saturating_add(1);
                Ok(false)
            }
            // The lists were already closed above: only the top level remains here.
            Some(Border::List) | None => Ok(true),
        }
    }
}

/// Validates the signature in a single pass and counts its top-level types.
fn count_types(bytes: &[u8]) -> Result<usize, ErrorCable> {
    if bytes.len() > LONG_MAXIMUM_SIGNATURE {
        return Err(ErrorCable::SignatureTooMuchLong {
            length: bytes.len(),
        });
    }
    let mut stack_frame = Stack::new_instance();
    let mut quantity = 0_usize;
    for &source_code in bytes {
        let first_level = match source_code {
            b'a' => {
                stack_frame.stack_items(Border::List)?;
                false
            }
            b'(' => {
                stack_frame.stack_items(Border::Structure { data_fields: 0 })?;
                false
            }
            b'{' => {
                if !matches!(stack_frame.top(), Some(Border::List)) {
                    return Err(ErrorCable::InputOutsideOfList);
                }
                stack_frame.stack_items(Border::Input { data_fields: 0 })?;
                false
            }
            b')' | b'}' => stack_frame.close_container(source_code)?,
            b'v' => stack_frame.complete_type(false)?,
            basic if is_basic(basic) => stack_frame.complete_type(true)?,
            other_item => {
                return Err(ErrorCable::CodeTypeInvalid {
                    source_code: other_item,
                });
            }
        };
        if first_level {
            quantity = quantity.saturating_add(1);
        }
    }
    if stack_frame.limit == 0 {
        Ok(quantity)
    } else {
        Err(ErrorCable::SignatureIncomplete)
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;
    use proptest::prelude::*;

    fn validates(signature: &str) -> bool {
        MethodSignature::new_instance(signature.as_bytes()).is_ok()
    }

    fn error(signature: &str) -> ErrorCable {
        MethodSignature::new_instance(signature.as_bytes()).unwrap_err()
    }

    fn reiterate(spoken_text: &str, times: usize) -> String {
        spoken_text.repeat(times)
    }

    #[test]
    fn accepts_real_at_spi_signatures() {
        for signature in [
            "",
            "siiva{sv}",
            "a((so)(so)(so)iiassusau)",
            "a((so)(so)(so)a(so)assusau)",
            "yyyyuua(yv)",
            "(so)",
            "a{ss}",
            "a{oa{sa{sv}}}",
            "h",
            "aai",
            "(i(ii))",
            "aiai",
            "(ii)(ii)",
        ] {
            assert!(validates(signature), "{signature}");
        }
    }

    #[test]
    fn rejects_types_the_specification_does_not_define_as_complete() {
        assert_eq!(error("aa"), ErrorCable::SignatureIncomplete);
        assert_eq!(error("(ii"), ErrorCable::SignatureIncomplete);
        assert_eq!(
            error("ii)"),
            ErrorCable::ShutdownUnexpected { source_code: b')' }
        );
        assert_eq!(error("a"), ErrorCable::SignatureIncomplete);
    }

    #[test]
    fn rejects_reserved_codes_and_nul() {
        for source_code in *b"rem*?@&^\0 " {
            assert_eq!(
                MethodSignature::new_instance(&[source_code]).unwrap_err(),
                ErrorCable::CodeTypeInvalid { source_code }
            );
        }
    }

    #[test]
    fn rejects_empty_structures_and_crossed_closers() {
        assert_eq!(error("()"), ErrorCable::StructureEmpties);
        assert_eq!(
            error("(i}"),
            ErrorCable::ShutdownUnexpected { source_code: b'}' }
        );
        assert_eq!(
            error("a{si)"),
            ErrorCable::ShutdownUnexpected { source_code: b')' }
        );
    }

    #[test]
    fn dictionary_entry_requires_list_two_types_and_basic_key() {
        assert_eq!(error("{ss}"), ErrorCable::InputOutsideOfList);
        assert_eq!(error("({ss})"), ErrorCable::InputOutsideOfList);
        assert_eq!(error("a(s{ss})"), ErrorCable::InputOutsideOfList);
        assert_eq!(error("a{}"), ErrorCable::InputWithFieldsInvalid);
        assert_eq!(error("a{s}"), ErrorCable::InputWithFieldsInvalid);
        assert_eq!(error("a{sss}"), ErrorCable::InputWithFieldsInvalid);
        assert_eq!(error("a{vs}"), ErrorCable::KeyNoBasic);
        assert_eq!(error("a{(i)s}"), ErrorCable::KeyNoBasic);
        assert_eq!(error("a{ais}"), ErrorCable::KeyNoBasic);
    }

    #[test]
    fn respects_length_limit() {
        assert!(validates(&reiterate("y", 255)));
        assert_eq!(
            error(&reiterate("y", 256)),
            ErrorCable::SignatureTooMuchLong { length: 256 }
        );
    }

    #[test]
    fn enforces_limit_of_32_lists() {
        assert!(validates(&format!("{}i", reiterate("a", 32))));
        assert_eq!(
            error(&format!("{}i", reiterate("a", 33))),
            ErrorCable::DepthListsExceeded
        );
    }

    #[test]
    fn respects_32_structure_limit() {
        let nested = |times| format!("{}i{}", reiterate("(", times), reiterate(")", times));
        assert!(validates(&nested(32)));
        assert_eq!(error(&nested(33)), ErrorCable::DepthStructuresExceeded);
    }

    #[test]
    fn allows_32_lists_and_32_structures_only() {
        let limit = format!(
            "{}{}i{}",
            reiterate("a", 32),
            reiterate("(", 32),
            reiterate(")", 32)
        );
        assert!(validates(&limit));
        let of_more = format!(
            "{}{}i{}",
            reiterate("a", 33),
            reiterate("(", 32),
            reiterate(")", 32)
        );
        assert_eq!(error(&of_more), ErrorCable::DepthListsExceeded);
    }

    #[test]
    fn entries_count_toward_total_depth() {
        let levels = |times| format!("{}i{}", reiterate("a{s", times), reiterate("}", times));
        assert!(validates(&levels(32)));
        // 32 lists with their entry are already 64: one more structure goes past the total.
        let of_more = format!("{}(i){}", reiterate("a{s", 32), reiterate("}", 32));
        assert_eq!(error(&of_more), ErrorCable::DepthTotalExceeded);
    }

    #[test]
    fn depth_state_is_released_on_close() {
        // Many consecutive lists are not nesting.
        assert!(validates(&reiterate("ai", 40)));
        assert!(validates(&format!(
            "{}{}",
            reiterate("(ai)", 30),
            reiterate("a(i)", 30)
        )));
    }

    #[test]
    fn nested_lists_close_together() {
        assert!(validates("(aaii)"));
        assert!(validates("a{saai}"));
        assert_eq!(error("a{aais}"), ErrorCable::KeyNoBasic);
    }

    #[test]
    fn single_type_requires_exactly_one() {
        assert!(TypeUnique::new_item(b"a{sv}").is_ok());
        assert_eq!(
            TypeUnique::new_item(b"ii"),
            Err(ErrorCable::SignatureNoUnitary { quantity: 2 })
        );
        assert_eq!(
            TypeUnique::new_item(b""),
            Err(ErrorCable::SignatureNoUnitary { quantity: 0 })
        );
    }

    #[test]
    fn traverses_complete_types() {
        let signature = MethodSignature::new_instance(b"siiva{sv}(i(ii))aai").unwrap();
        let types: Vec<&[u8]> = signature.types().map(TypeUnique::bytes).collect();
        let expected_values: [&[u8]; 7] = [b"s", b"i", b"i", b"v", b"a{sv}", b"(i(ii))", b"aai"];
        assert_eq!(types, expected_values);
        assert_eq!(MethodSignature::EMPTIES.types().count(), 0);
    }

    #[test]
    fn type_alignment_comes_from_first_code() {
        let alignment = |value_type: &str| {
            TypeUnique::new_item(value_type.as_bytes())
                .unwrap()
                .alignment()
        };
        assert_eq!(alignment("a(tt)"), Alignment::Four);
        assert_eq!(alignment("(yy)"), Alignment::Eight);
        assert_eq!(alignment("v"), Alignment::One);
    }

    #[test]
    fn decomposes_lists_structures_and_entries() {
        let listing = TypeUnique::new_item(b"a(si)").unwrap();
        let structure = listing.element().unwrap();
        assert_eq!(structure.bytes(), b"(si)");
        let data_fields: Vec<u8> = structure
            .data_fields()
            .unwrap()
            .map(TypeUnique::source_code)
            .collect();
        assert_eq!(data_fields, *b"si");
        assert_eq!(structure.element(), None);

        let dictionary = TypeUnique::new_item(b"a{sv}").unwrap();
        assert!(dictionary.is_dictionary());
        assert!(!listing.is_dictionary());
        let input_entry = dictionary.element().unwrap();
        let data_fields: Vec<u8> = input_entry
            .data_fields()
            .unwrap()
            .map(TypeUnique::source_code)
            .collect();
        assert_eq!(data_fields, *b"sv");
        assert!(TypeUnique::new_item(b"i").unwrap().data_fields().is_none());
    }

    /// Simple recursive oracle: returns what remains after a complete type.
    fn oracle_type(signature: &[u8], lists: u8, structures: u8, total: u8) -> Option<&[u8]> {
        if total > 64 {
            return None;
        }
        let (source_code, remainder) = signature.split_first()?;
        match source_code {
            b'y' | b'b' | b'n' | b'q' | b'i' | b'u' | b'x' | b't' | b'd' | b'h' | b's' | b'o'
            | b'g' | b'v' => Some(remainder),
            b'a' => {
                if lists >= 32 {
                    return None;
                }
                if let Some(interior) = remainder.strip_prefix(b"{") {
                    let (keycode, interior) = interior.split_first()?;
                    if !is_basic(*keycode) {
                        return None;
                    }
                    if total.saturating_add(2) > 64 {
                        return None;
                    }
                    let after_value = oracle_type(interior, lists + 1, structures, total + 2)?;
                    return after_value.strip_prefix(b"}");
                }
                oracle_type(remainder, lists + 1, structures, total + 1)
            }
            b'(' => {
                if structures >= 32 {
                    return None;
                }
                let mut current_item = oracle_type(remainder, lists, structures + 1, total + 1)?;
                while !current_item.starts_with(b")") {
                    current_item = oracle_type(current_item, lists, structures + 1, total + 1)?;
                }
                current_item.strip_prefix(b")")
            }
            _ => None,
        }
    }

    fn oracle(signature: &[u8]) -> bool {
        if signature.len() > 255 {
            return false;
        }
        let mut current_item = signature;
        while !current_item.is_empty() {
            match oracle_type(current_item, 0, 0, 0) {
                Some(remainder) => current_item = remainder,
                None => return false,
            }
        }
        true
    }

    fn any_signature() -> impl Strategy<Value = Vec<u8>> {
        let alphabet = prop::sample::select(b"ybnqiuxtdhsogv(){}aaa".to_vec());
        prop::collection::vec(alphabet, 0..48)
    }

    proptest! {
        #[test]
        fn matches_with_the_oracle_recursive(signature in any_signature()) {
            prop_assert_eq!(MethodSignature::new_instance(&signature).is_ok(), oracle(&signature));
        }

        #[test]
        fn bytes_to_the_random_never_break_the_validator(signature in prop::collection::vec(any::<u8>(), 0..300)) {
            let _ = MethodSignature::new_instance(&signature);
            let _ = TypeUnique::new_item(&signature);
        }

        #[test]
        fn the_types_of_a_signature_validates_the_reconstruct(signature in any_signature()) {
            if let Ok(validates) = MethodSignature::new_instance(&signature) {
                let mut combined = Vec::new();
                for value_type in validates.types() {
                    prop_assert!(TypeUnique::new_item(value_type.bytes()).is_ok());
                    combined.extend_from_slice(value_type.bytes());
                }
                prop_assert_eq!(combined, signature);
            }
        }
    }
}
