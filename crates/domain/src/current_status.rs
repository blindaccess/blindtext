//! accessibility states and compact set for the 64 positions of the protocol.

/// accessibility state defined by AT-SPI 2.62.0.
///
/// the discriminant matches the value transmitted in the protocol.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[repr(u8)]
pub enum State {
    Invalid = 0,
    ActiveState = 1,
    Armed = 2,
    Busy = 3,
    Marked = 4,
    Collapsed = 5,
    Obsolete = 6,
    Editable = 7,
    EnabledState = 8,
    Expandable = 9,
    ExpandedState = 10,
    Focusable = 11,
    Focused = 12,
    HasHelpPopup = 13,
    Horizontal = 14,
    Minimized = 15,
    Modal = 16,
    SeveralLines = 17,
    SelectionMultiple = 18,
    Opaque = 19,
    Pressed = 20,
    Resizable = 21,
    Selectable = 22,
    Picked = 23,
    Sensitive = 24,
    VisibleInScreen = 25,
    ALine = 26,
    Stale = 27,
    Transient = 28,
    Vertical = 29,
    Visible = 30,
    ManagesDescendants = 31,
    Indeterminate = 32,
    Mandatory = 33,
    Truncated = 34,
    Animated = 35,
    InputInvalidates = 36,
    AllowsAutocompletado = 37,
    TextSelectable = 38,
    Defaulted = 39,
    Visited = 40,
    Verifiable = 41,
    HasMenuPopup = 42,
    OnlyReading = 43,
}

impl State {
    /// converts a protocol value and rejects values outside the enumeration.
    #[must_use]
    pub const fn from_value(input_value: u32) -> Option<Self> {
        Some(match input_value {
            0 => Self::Invalid,
            1 => Self::ActiveState,
            2 => Self::Armed,
            3 => Self::Busy,
            4 => Self::Marked,
            5 => Self::Collapsed,
            6 => Self::Obsolete,
            7 => Self::Editable,
            8 => Self::EnabledState,
            9 => Self::Expandable,
            10 => Self::ExpandedState,
            11 => Self::Focusable,
            12 => Self::Focused,
            13 => Self::HasHelpPopup,
            14 => Self::Horizontal,
            15 => Self::Minimized,
            16 => Self::Modal,
            17 => Self::SeveralLines,
            18 => Self::SelectionMultiple,
            19 => Self::Opaque,
            20 => Self::Pressed,
            21 => Self::Resizable,
            22 => Self::Selectable,
            23 => Self::Picked,
            24 => Self::Sensitive,
            25 => Self::VisibleInScreen,
            26 => Self::ALine,
            27 => Self::Stale,
            28 => Self::Transient,
            29 => Self::Vertical,
            30 => Self::Visible,
            31 => Self::ManagesDescendants,
            32 => Self::Indeterminate,
            33 => Self::Mandatory,
            34 => Self::Truncated,
            35 => Self::Animated,
            36 => Self::InputInvalidates,
            37 => Self::AllowsAutocompletado,
            38 => Self::TextSelectable,
            39 => Self::Defaulted,
            40 => Self::Visited,
            41 => Self::Verifiable,
            42 => Self::HasMenuPopup,
            43 => Self::OnlyReading,
            _ => return None,
        })
    }

    /// returns the bit position that represents this state.
    #[must_use]
    pub const fn item_index(self) -> u32 {
        self as u32
    }
}

/// set of states in the 64-bit AT-SPI format.
///
/// bits this version does not yet know are kept when reading and modifying the set.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub struct StateSet(u64);

impl StateSet {
    /// builds a set from the bits received, without discarding unknown bits.
    #[must_use]
    pub const fn desde_bits(bits: u64) -> Self {
        Self(bits)
    }

    /// returns the 64 bits, including those this version does not yet interpret.
    #[must_use]
    pub const fn bits(self) -> u64 {
        self.0
    }

    /// indicates whether the state is present.
    #[must_use]
    pub const fn includes(self, current_status: State) -> bool {
        self.0 & (1_u64 << current_status.item_index()) != 0
    }

    /// Checks an untrusted index. Indices outside 0..64 never produce a shift.
    #[must_use]
    pub const fn contains_index(self, item_index: u32) -> bool {
        if item_index >= u64::BITS {
            false
        } else {
            self.0 & (1_u64 << item_index) != 0
        }
    }

    /// adds a state and keeps all other bits.
    pub fn insert_item(&mut self, current_status: State) {
        self.0 |= 1_u64 << current_status.item_index();
    }

    /// removes a state and keeps all other bits.
    pub fn remove_from(&mut self, current_status: State) {
        self.0 &= !(1_u64 << current_status.item_index());
    }

    /// adds an external index; returns `false` if it does not fit in the 64 bits.
    pub fn insert_index(&mut self, item_index: u32) -> bool {
        if item_index >= u64::BITS {
            return false;
        }
        self.0 |= 1_u64 << item_index;
        true
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod test_suite {
    use super::{State, StateSet};

    #[test]
    fn recognizes_every_reference_state() {
        for input_value in 0..=43 {
            let current_status =
                State::from_value(input_value).expect("valor enumerado en la referencia");
            assert_eq!(current_status.item_index(), input_value);
        }
        assert_eq!(State::from_value(44), None);
        assert_eq!(State::from_value(u32::MAX), None);
        assert_eq!(State::Defaulted.item_index(), 39);
    }

    #[test]
    fn uses_limits_of_64_bit_set() {
        let mut item_set = StateSet::default();
        assert!(item_set.insert_index(0));
        assert!(item_set.insert_index(63));
        assert!(!item_set.insert_index(64));
        assert!(!item_set.insert_index(u32::MAX));
        assert!(item_set.contains_index(0));
        assert!(item_set.contains_index(63));
        assert!(!item_set.contains_index(64));
        assert!(!item_set.contains_index(u32::MAX));
        assert_eq!(item_set.bits(), (1_u64 << 0) | (1_u64 << 63));
    }

    #[test]
    fn updates_known_states_without_losing_unknown_bits() {
        let bit_unknown = 1_u64 << 60;
        let mut item_set = StateSet::desde_bits(bit_unknown);
        item_set.insert_item(State::OnlyReading);
        assert!(item_set.includes(State::OnlyReading));
        item_set.remove_from(State::OnlyReading);
        assert_eq!(item_set.bits(), bit_unknown);
    }

    #[test]
    fn preserves_unknown_bit_44_and_rejects_value_as_state() {
        let mut item_set = StateSet::default();
        assert!(item_set.insert_index(44));
        assert!(item_set.contains_index(44));
        assert_eq!(item_set.bits(), 1_u64 << 44);
        assert_eq!(State::from_value(44), None);
    }
}
