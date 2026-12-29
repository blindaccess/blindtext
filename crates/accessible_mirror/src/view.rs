//! Read-only view of a mirror object.

use domain::{AccessibleObject, Attributes, ObjectId, Role, State, StateSet};

use super::Mirror;
use super::interfaces::Interfaces;
use crate::option_flags;

/// Application an object belongs to: position in the mirror's list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ApplicationId(pub(super) u16);

impl ApplicationId {
    /// The number, to display it.
    #[must_use]
    pub const fn input_value(self) -> u16 {
        self.0
    }
}

/// The data of an object, borrowed from the mirror. Data that an event announced as changed,
/// without carrying the value, keeps its old value but is reported in [`obsolete`](Self::obsolete).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewObject<'a> {
    pub id: ObjectId,
    pub application_layer: ApplicationId,
    pub role: Role,
    pub states: StateSet,
    pub object_name: Option<&'a str>,
    pub details: Option<&'a str>,
    pub parent_node: Option<ObjectId>,
    pub amount_children: Option<u32>,
    pub index_in_parent: Option<u32>,
    pub interfaces: Interfaces,
    pub(super) option_flags: u16,
}

impl<'a> ViewObject<'a> {
    /// The object reported that it is destroyed.
    #[must_use]
    pub const fn defunct(&self) -> bool {
        self.option_flags & option_flags::DEFUNCT != 0
    }

    /// `true` if the data of that `OBSOLETE_*` flag is stale.
    #[must_use]
    pub const fn obsolete(&self, option_flag: u16) -> bool {
        self.option_flags & option_flag != 0
    }

    /// `true` if any stale data asks to query the object.
    #[must_use]
    pub const fn with_data_obsolete(&self) -> bool {
        self.option_flags & option_flags::ALL_OBSOLETE != 0
    }

    /// The name that another object may take from this one: never the one of a password, nor of an object that
    /// is gone or whose role nobody knows now.
    #[must_use]
    pub fn lent_name(&self) -> Option<&'a str> {
        let object = self.as_domain();
        object
            .object_name
            .filter(|_| !self.defunct() && !object.role.is_private())
    }

    /// The view the domain uses. A stale name or description comes out as unknown. Attributes do
    /// not travel here because the domain asks for borrowed pairs from a list, and the mirror
    /// stores them packed in the arena: they are read with `Mirror::attributes`.
    #[must_use]
    pub fn as_domain(&self) -> AccessibleObject<'a> {
        AccessibleObject {
            id: self.id,
            role: if self.obsolete(option_flags::OBSOLETE_ROLE) {
                Role::Invalid
            } else {
                self.role
            },
            states: self.states,
            object_name: self
                .object_name
                .filter(|_| !self.obsolete(option_flags::OBSOLETE_NAME)),
            details: self
                .details
                .filter(|_| !self.obsolete(option_flags::OBSOLETE_DESCRIPTION)),
            parent_node: self
                .parent_node
                .filter(|_| !self.obsolete(option_flags::OBSOLETE_PARENT)),
            amount_children: self.amount_children,
            size_of_group: None,
            index_in_parent: self
                .index_in_parent
                .filter(|_| !self.obsolete(option_flags::OBSOLETE_INDEX)),
            attributes: Attributes::default(),
        }
    }
}

impl Mirror {
    /// `false` if the object manages its descendants (`ATSPI_STATE_MANAGES_DESCENDANTS`): asking it
    /// for its children can create thousands of objects at once in virtual tables and trees. An
    /// unknown object is not queried either.
    #[must_use]
    pub fn can_query_children(&self, id: ObjectId) -> bool {
        let states = self
            .accessible_object(id)
            .filter(|view| !view.defunct() && !view.obsolete(option_flags::OBSOLETE_STATES))
            .map(|view| view.states);
        can_request_children(states)
    }
}

/// Virtual containers manage children that a read must not materialize.
#[must_use]
pub fn can_request_children(states: Option<StateSet>) -> bool {
    states.is_some_and(|states| {
        !states.includes(State::ManagesDescendants) && !states.includes(State::Invalid)
    })
}

#[cfg(test)]
mod test_suite {
    use super::*;

    #[test]
    fn queries_only_children_with_known_nonvirtual_states() {
        assert!(!can_request_children(None));
        let mut states = StateSet::default();
        assert!(can_request_children(Some(states)));
        states.insert_item(State::ManagesDescendants);
        assert!(!can_request_children(Some(states)));
        assert!(!can_request_children(Some(StateSet::from_bits(1))));
    }
}
