//! Interfaces of an object as a bitmask, to store them in 32 bits per object.

/// What an application lets do with an object. The order is the one of the bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Interface {
    Accessible,
    Action,
    Application,
    Collection,
    Component,
    Document,
    EditableText,
    Hyperlink,
    Hypertext,
    Image,
    Selection,
    Socket,
    Table,
    TableCell,
    Text,
    Value,
}

/// Interfaces of an object, one bit for each [`Interface`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Interfaces(u32);

impl Interfaces {
    /// The raw mask.
    #[must_use]
    pub const fn from_bits(bits: u32) -> Self {
        Self(bits)
    }

    /// The raw mask.
    #[must_use]
    pub const fn bits(self) -> u32 {
        self.0
    }

    /// Adds an interface.
    pub const fn add(&mut self, interface: Interface) {
        self.0 |= 1 << interface as u8;
    }

    /// Tells whether the object has an interface.
    #[must_use]
    pub const fn has(self, interface: Interface) -> bool {
        self.0 & 1 << interface as u8 != 0
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    #[test]
    fn each_interface_uses_its_own_bit() {
        let mut interfaces = Interfaces::default();
        for interface in [Interface::Text, Interface::Accessible, Interface::Text] {
            interfaces.add(interface);
        }
        assert!(interfaces.has(Interface::Text) && interfaces.has(Interface::Accessible));
        assert!(!interfaces.has(Interface::Table) && !interfaces.has(Interface::Value));
        assert_eq!(interfaces.bits().count_ones(), 2);
        assert_eq!(Interfaces::from_bits(interfaces.bits()), interfaces);
    }
}
