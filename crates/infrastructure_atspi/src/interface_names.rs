//! The name that the protocol gives to each interface of an object.

use accessible_mirror::interfaces::Interface;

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

/// Each interface with its name.
pub const INTERFACE_NAMES: [(Interface, &str); 16] = [
    (Interface::Accessible, INTERFACE_ORG_A11Y_ATSPI_ACCESSIBLE),
    (Interface::Action, INTERFACE_ORG_A11Y_ATSPI_ACTION),
    (Interface::Application, INTERFACE_ORG_A11Y_ATSPI_APPLICATION),
    (Interface::Collection, INTERFACE_ORG_A11Y_ATSPI_COLLECTION),
    (Interface::Component, INTERFACE_ORG_A11Y_ATSPI_COMPONENT),
    (Interface::Document, INTERFACE_ORG_A11Y_ATSPI_DOCUMENT),
    (
        Interface::EditableText,
        INTERFACE_ORG_A11Y_ATSPI_EDITABLE_TEXT,
    ),
    (Interface::Hyperlink, INTERFACE_ORG_A11Y_ATSPI_HYPERLINK),
    (Interface::Hypertext, INTERFACE_ORG_A11Y_ATSPI_HYPERTEXT),
    (Interface::Image, INTERFACE_ORG_A11Y_ATSPI_IMAGE),
    (Interface::Selection, INTERFACE_ORG_A11Y_ATSPI_SELECTION),
    (Interface::Socket, INTERFACE_ORG_A11Y_ATSPI_SOCKET),
    (Interface::Table, INTERFACE_ORG_A11Y_ATSPI_TABLE),
    (Interface::TableCell, INTERFACE_ORG_A11Y_ATSPI_TABLE_CELL),
    (Interface::Text, INTERFACE_ORG_A11Y_ATSPI_TEXT),
    (Interface::Value, INTERFACE_ORG_A11Y_ATSPI_VALUE),
];

/// The interface that has a name. The ones that the reader does not use have none.
#[must_use]
pub fn interface_named(name: &str) -> Option<Interface> {
    INTERFACE_NAMES
        .iter()
        .find_map(|(interface, known)| (*known == name).then_some(*interface))
}

#[cfg(test)]
mod test_suite {
    use super::*;

    // A repeated name or interface would hide another one.
    #[test]
    fn each_name_is_of_one_interface() {
        for (index, (interface, name)) in INTERFACE_NAMES.iter().enumerate() {
            assert_eq!(*interface as usize, index);
            assert_eq!(interface_named(name), Some(*interface));
        }
        assert_eq!(interface_named("org.example.Other"), None);
    }
}
