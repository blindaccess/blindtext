//! Interfaces of an object as a bitmask, to store them in 32 bits per object.

use crate::generated::constants::{
    INTERFACE_ORG_A11Y_ATSPI_ACCESSIBLE, INTERFACE_ORG_A11Y_ATSPI_ACTION,
    INTERFACE_ORG_A11Y_ATSPI_APPLICATION, INTERFACE_ORG_A11Y_ATSPI_COLLECTION,
    INTERFACE_ORG_A11Y_ATSPI_COMPONENT, INTERFACE_ORG_A11Y_ATSPI_DOCUMENT,
    INTERFACE_ORG_A11Y_ATSPI_EDITABLE_TEXT, INTERFACE_ORG_A11Y_ATSPI_HYPERLINK,
    INTERFACE_ORG_A11Y_ATSPI_HYPERTEXT, INTERFACE_ORG_A11Y_ATSPI_IMAGE,
    INTERFACE_ORG_A11Y_ATSPI_SELECTION, INTERFACE_ORG_A11Y_ATSPI_SOCKET,
    INTERFACE_ORG_A11Y_ATSPI_TABLE, INTERFACE_ORG_A11Y_ATSPI_TABLE_CELL,
    INTERFACE_ORG_A11Y_ATSPI_TEXT, INTERFACE_ORG_A11Y_ATSPI_VALUE,
};

/// The interfaces an accessible object can have, in the order of their bits.
pub const INTERFACES_OBJECT: [&str; 16] = [
    INTERFACE_ORG_A11Y_ATSPI_ACCESSIBLE,
    INTERFACE_ORG_A11Y_ATSPI_ACTION,
    INTERFACE_ORG_A11Y_ATSPI_APPLICATION,
    INTERFACE_ORG_A11Y_ATSPI_COLLECTION,
    INTERFACE_ORG_A11Y_ATSPI_COMPONENT,
    INTERFACE_ORG_A11Y_ATSPI_DOCUMENT,
    INTERFACE_ORG_A11Y_ATSPI_EDITABLE_TEXT,
    INTERFACE_ORG_A11Y_ATSPI_HYPERLINK,
    INTERFACE_ORG_A11Y_ATSPI_HYPERTEXT,
    INTERFACE_ORG_A11Y_ATSPI_IMAGE,
    INTERFACE_ORG_A11Y_ATSPI_SELECTION,
    INTERFACE_ORG_A11Y_ATSPI_SOCKET,
    INTERFACE_ORG_A11Y_ATSPI_TABLE,
    INTERFACE_ORG_A11Y_ATSPI_TABLE_CELL,
    INTERFACE_ORG_A11Y_ATSPI_TEXT,
    INTERFACE_ORG_A11Y_ATSPI_VALUE,
];

/// Interfaces of an object, one bit per interface of [`INTERFACES_OBJECT`]. Unknown ones are
/// ignored.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Interfaces(u32);

impl Interfaces {
    /// The raw mask.
    #[must_use]
    pub const fn desde_bits(bits: u32) -> Self {
        Self(bits)
    }

    /// The raw mask.
    #[must_use]
    pub const fn bits(self) -> u32 {
        self.0
    }

    /// The bit of an interface by its full name, or zero if it is not known.
    #[must_use]
    pub fn bit_de(object_name: &str) -> u32 {
        for (item_position, recognized) in INTERFACES_OBJECT.iter().enumerate() {
            if *recognized == object_name {
                return 1_u32 << item_position;
            }
        }
        0
    }

    /// Adds an interface by its name.
    pub fn add_to_end(&mut self, object_name: &str) {
        self.0 |= Self::bit_de(object_name);
    }

    /// `true` if the object has the interface with that name.
    #[must_use]
    pub fn has(self, object_name: &str) -> bool {
        let bit = Self::bit_de(object_name);
        bit != 0 && self.0 & bit == bit
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    #[test]
    fn each_interface_uses_its_own_bit() {
        let mut interfaces = Interfaces::default();
        interfaces.add_to_end("org.a11y.atspi.Text");
        interfaces.add_to_end("org.a11y.atspi.Accessible");
        interfaces.add_to_end("org.example.Otra");
        assert!(interfaces.has("org.a11y.atspi.Text"));
        assert!(interfaces.has("org.a11y.atspi.Accessible"));
        assert!(!interfaces.has("org.a11y.atspi.Table"));
        assert!(!interfaces.has("org.example.Otra"));
        assert_eq!(interfaces.bits().count_ones(), 2);
    }

    #[test]
    fn interfaces_are_not_duplicated() {
        for (item_index, object_name) in INTERFACES_OBJECT.iter().enumerate() {
            assert!(!INTERFACES_OBJECT[..item_index].contains(object_name));
        }
    }
}
