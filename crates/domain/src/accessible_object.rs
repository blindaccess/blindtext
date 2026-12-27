//! Borrowed views of the accessible mirror and local identity without transport data.

use crate::{Role, State, StateSet, object_current};
use std::num::NonZeroU32;

/// 32-bit local identifier, unique during an object's life in the mirror.
///
/// Zero represents absence outside this type. The mirror assigns global identifiers across
/// applications and must not recycle them while references exist. It is not a direct arena index
/// nor a bus identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(transparent)]
pub struct ObjectId(NonZeroU32);

impl ObjectId {
    /// Returns absence for the reserved value zero.
    #[must_use]
    pub const fn new_item(input_value: u32) -> Option<Self> {
        match NonZeroU32::new(input_value) {
            Some(input_value) => Some(Self(input_value)),
            None => None,
        }
    }

    /// underlying numeric value of the identifier.
    #[must_use]
    pub const fn input_value(self) -> u32 {
        self.0.get()
    }
}

/// borrowed pairs from the mirror; empty values are kept.
///
/// The adapter keeps the order received. With repeated keys, `obtener` returns the first, without
/// reserving memory or normalizing the content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Attributes<'a>(&'a [(&'a str, &'a str)]);

impl<'a> Attributes<'a> {
    /// wraps a borrowed slice of key-value pairs.
    #[must_use]
    pub const fn new_entries(pairs: &'a [(&'a str, &'a str)]) -> Self {
        Self(pairs)
    }

    /// borrowed slice of key-value pairs.
    #[must_use]
    pub const fn pairs(self) -> &'a [(&'a str, &'a str)] {
        self.0
    }

    /// Looks up the first value associated with the given key.
    #[must_use]
    pub fn retrieve_value(self, keycode: &str) -> Option<&'a str> {
        self.0.iter().find_map(|(object_name, input_value)| {
            (*object_name == keycode).then_some(*input_value)
        })
    }
}

/// data available to present an object; `None` indicates unknown data. Empty strings are known
/// empty data, distinct from absence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccessibleObject<'a> {
    pub id: ObjectId,
    pub role: Role,
    pub states: StateSet,
    pub object_name: Option<&'a str>,
    pub details: Option<&'a str>,
    pub parent_node: Option<ObjectId>,
    /// number of own children; it does not represent the size of this object's group.
    pub amount_children: Option<u32>,
    /// known total of sibling elements that form this object's group.
    pub size_of_group: Option<u32>,
    /// zero-based index reported by the mirror.
    pub index_in_parent: Option<u32>,
    pub attributes: Attributes<'a>,
}

impl AccessibleObject<'_> {
    /// Indicates whether the help the object declares can be announced without giving its text.
    #[must_use]
    pub fn has_help_without_description(&self) -> bool {
        object_current(self.states)
            && self.states.includes(State::HasHelpPopup)
            && self.details.is_none_or(|details| details.trim().is_empty())
    }

    /// The object is ready to activate its action and is not yet shown as pressed.
    #[must_use]
    pub const fn has_activation_prepared(&self) -> bool {
        object_current(self.states)
            && self.states.includes(State::EnabledState)
            && self.states.includes(State::Sensitive)
            && self.states.includes(State::Armed)
            && !self.states.includes(State::Pressed)
    }

    /// It may cover the point where it is drawn if the layer places it in front.
    #[must_use]
    pub const fn is_opaque_in_screen(&self) -> bool {
        object_current(self.states)
            && self.states.includes(State::Opaque)
            && self.states.includes(State::Visible)
            && self.states.includes(State::VisibleInScreen)
    }
}

/// Absence of focus, window or application is explicit when starting or losing them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Focus(pub Option<ObjectId>);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WindowActive(pub Option<ObjectId>);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ApplicationActive(pub Option<ObjectId>);

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::*;

    #[test]
    fn zero_identity_reservation_and_absence_use_four_bytes() {
        assert!(ObjectId::new_item(0).is_none());
        assert_eq!(
            ObjectId::new_item(u32::MAX).unwrap().input_value(),
            u32::MAX
        );
        assert_eq!(std::mem::size_of::<Option<ObjectId>>(), 4);
        assert_eq!(Focus::default(), Focus(None));
    }

    #[test]
    fn announces_help_only_when_description_is_missing_and_object_is_current() {
        let mut accessible_object = AccessibleObject {
            id: ObjectId::new_item(1).unwrap(),
            role: Role::ControlButton,
            states: StateSet::default(),
            object_name: Some("Origen"),
            details: None,
            parent_node: None,
            amount_children: None,
            size_of_group: None,
            index_in_parent: None,
            attributes: Attributes::default(),
        };
        assert!(!accessible_object.has_help_without_description());
        accessible_object.states.insert_item(State::HasHelpPopup);
        assert!(accessible_object.has_help_without_description());
        accessible_object.details = Some("  ");
        assert!(accessible_object.has_help_without_description());
        accessible_object.details = Some("Ruta de origen");
        assert!(!accessible_object.has_help_without_description());
        accessible_object.details = None;
        accessible_object.states.insert_item(State::Stale);
        assert!(!accessible_object.has_help_without_description());
    }

    #[test]
    fn distinguishes_armed_pressed_and_unavailable_controls() {
        let mut accessible_object = AccessibleObject {
            id: ObjectId::new_item(1).unwrap(),
            role: Role::ControlButton,
            states: StateSet::default(),
            object_name: Some("Confirmar"),
            details: None,
            parent_node: None,
            amount_children: None,
            size_of_group: None,
            index_in_parent: None,
            attributes: Attributes::default(),
        };
        accessible_object.states.insert_item(State::EnabledState);
        accessible_object.states.insert_item(State::Sensitive);
        assert!(!accessible_object.has_activation_prepared());
        accessible_object.states.insert_item(State::Armed);
        assert!(accessible_object.has_activation_prepared());
        for current_status in [State::Pressed, State::Stale, State::Obsolete] {
            let mut other_item = accessible_object;
            other_item.states.insert_item(current_status);
            assert!(!other_item.has_activation_prepared(), "{current_status:?}");
        }
        for current_status in [State::EnabledState, State::Sensitive] {
            let mut other_item = accessible_object;
            other_item.states.remove_from(current_status);
            assert!(!other_item.has_activation_prepared(), "{current_status:?}");
        }
    }

    #[test]
    fn attributes_distinguish_empty_missing_and_duplicate() {
        let pairs = [("nombre", ""), ("nivel", "2"), ("nivel", "3")];
        let attributes = Attributes::new_entries(&pairs);
        assert_eq!(attributes.retrieve_value("nombre"), Some(""));
        assert_eq!(attributes.retrieve_value("ausente"), None);
        assert_eq!(attributes.retrieve_value("nivel"), Some("2"));
        assert_eq!(attributes.pairs(), &pairs);
    }
}
