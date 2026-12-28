//! Role of the edit marks that Chromium publishes only in `xml-roles`.

use domain::Role;

use super::attributes::Attributes;
use super::table::{Field, Slot, TableApplication, option_flags};

// The role of an object. The attributes of before may name an edit that is over.
pub(super) fn role_in(table: &TableApplication, position: u32, slot: &Slot) -> Role {
    let attributes = table
        .bytes(position, Field::Attributes)
        .filter(|_| !slot.has(option_flags::OBSOLETE_ATTRIBUTES));
    presented_role(slot.role, attributes)
}

// Chromium exposes `suggestion`, `insertion` and `deletion` as a section and names the ARIA role
// separately.
fn presented_role(value: u32, attributes: Option<&[u8]>) -> Role {
    let role = Role::from_value(value);
    if role != Role::Section {
        return role;
    }
    let xml_roles =
        attributes.and_then(|bytes| Attributes::new_entries(bytes).retrieve_value("xml-roles"));
    match xml_roles.and_then(|roles| roles.split_ascii_whitespace().next()) {
        Some("suggestion") => Role::Suggestion,
        Some("insertion") => Role::TextInserted,
        Some("deletion") => Role::TextDeleted,
        _ => role,
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;
    use crate::mirror::attributes::add_attribute;

    // Builds the attributes as the mirror stores them.
    fn with_xml_roles(value: &str) -> Vec<u8> {
        let mut bundle = Vec::new();
        assert!(add_attribute(&mut bundle, "xml-roles", value));
        bundle
    }

    #[test]
    fn chromium_sections_take_the_aria_edit_role() {
        let section = Role::Section.input_value();
        for (xml_role, expected) in [
            ("suggestion", Role::Suggestion),
            ("insertion", Role::TextInserted),
            ("deletion", Role::TextDeleted),
            ("region", Role::Section),
        ] {
            let bundle = with_xml_roles(xml_role);
            assert_eq!(presented_role(section, Some(&bundle)), expected);
        }
        assert_eq!(presented_role(section, None), Role::Section);
    }

    #[test]
    fn other_roles_ignore_xml_roles() {
        let bundle = with_xml_roles("suggestion");
        let paragraph = Role::Paragraph.input_value();
        assert_eq!(presented_role(paragraph, Some(&bundle)), Role::Paragraph);
    }
}
