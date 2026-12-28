//! State and texts of a slot in the mirror.

use std::cell::Cell;

#[cfg(any(target_os = "linux", test))]
use super::TableApplication;
use super::{TextContent, UNKNOWN, option_flags};
#[cfg(any(target_os = "linux", test))]
use crate::mirror::Extents;
use crate::mirror::late_changes::LateChanges;

/// An object. No pointers: the texts are positions in the arena and the parent is an identifier.
#[derive(Clone, Debug)]
pub struct Slot {
    pub id: u32,
    pub role: u32,
    pub states: u64,
    pub parent_node: u32,
    pub item_index: i32,
    pub children: i32,
    pub interfaces: u32,
    pub option_flags: u16,
    /// What the events have written since it was last asked.
    pub(in crate::mirror) late: LateChanges,
    pub usage_text: Cell<bool>,
    /// When its children last changed their order.
    pub(in crate::mirror) children_changed: u32,
    /// When its index among its siblings was learned.
    pub(in crate::mirror) index_known: u32,
    pub file_path: TextContent,
    pub object_name: TextContent,
    pub details: TextContent,
    pub attributes: TextContent,
    pub relations: TextContent,
    #[cfg(any(target_os = "linux", test))]
    pub(in crate::mirror) extents: Extents,
    #[cfg(any(target_os = "linux", test))]
    pub(in crate::mirror) extents_revision: u32,
}

impl Slot {
    // Leaves the slot ready for a new object.
    pub(super) const fn empties() -> Self {
        Self {
            id: 0,
            role: 0,
            states: 0,
            parent_node: 0,
            item_index: UNKNOWN,
            children: UNKNOWN,
            interfaces: 0,
            option_flags: 0,
            late: LateChanges::NONE,
            usage_text: Cell::new(false),
            children_changed: 0,
            index_known: 0,
            file_path: TextContent::ABSENT,
            object_name: TextContent::ABSENT,
            details: TextContent::ABSENT,
            attributes: TextContent::ABSENT,
            relations: TextContent::ABSENT,
            #[cfg(any(target_os = "linux", test))]
            extents: Extents {
                x: 0,
                y: 0,
                width: 0,
                height: 0,
            },
            #[cfg(any(target_os = "linux", test))]
            extents_revision: 0,
        }
    }

    // Marks a new slot whose record and box are still unknown.
    pub(super) fn marker(id: u32) -> Self {
        let mut slot = Self::empties();
        slot.id = id;
        slot.usage_text.set(true);
        slot.option_flags =
            option_flags::MARKER | option_flags::ALL_OBSOLETE | option_flags::OBSOLETE_GEOMETRY;
        slot
    }

    // Expires the box and the pending queries of this slot.
    pub(in crate::mirror) fn invalidate_extents(&mut self) {
        self.option_flags |= option_flags::OBSOLETE_GEOMETRY;
        #[cfg(any(target_os = "linux", test))]
        {
            self.extents_revision = self.extents_revision.wrapping_add(1);
        }
    }

    // Changes the parent and expires the box if its reference changed.
    pub(in crate::mirror) fn set_parent(&mut self, parent: u32) {
        if self.parent_node != parent {
            self.parent_node = parent;
            self.invalidate_extents();
        }
    }

    // Forget its box and its place among the siblings, which an event has just changed.
    pub(in crate::mirror) fn leave_siblings(&mut self) {
        self.invalidate_extents();
        self.option_flags |= option_flags::OBSOLETE_INDEX;
        // The index that is on its way may be the one that it had in the other parent.
        if !self.has(option_flags::MARKER) {
            self.late.note_data(option_flags::OBSOLETE_INDEX);
        }
    }

    // Write the role that the cache gives. An answer on its way may give the one that it had before.
    pub(in crate::mirror) fn take_role(&mut self, role: u32) {
        if self.role == role {
            return;
        }
        let is_private = |role| domain::Role::from_value(role).is_private();
        if !self.has(option_flags::MARKER) && (is_private(self.role) || is_private(role)) {
            self.late.note_private();
        }
        self.role = role;
        self.late.note_data(option_flags::OBSOLETE_ROLE);
    }

    // Note as new the data that the cache has just given. The role is noted when it changes.
    pub(in crate::mirror) const fn note_card(&mut self) {
        let mut data = option_flags::OBSOLETE_NAME
            | option_flags::OBSOLETE_DESCRIPTION
            | option_flags::OBSOLETE_PARENT
            | option_flags::OBSOLETE_INTERFACES;
        if self.item_index != UNKNOWN {
            data |= option_flags::OBSOLETE_INDEX;
        }
        if self.children != UNKNOWN {
            data |= option_flags::OBSOLETE_CHILDREN;
        }
        self.late.note_data(data & !self.option_flags);
        if !self.has(option_flags::OBSOLETE_STATES) {
            self.late.note_states();
        }
    }

    // Keeps the validity of the geometry and the table when updating the record.
    pub(in crate::mirror) fn set_cache_flags(&mut self, flags: u16) {
        if self.has(option_flags::DEFUNCT) {
            self.invalidate_extents();
        }
        let retained = option_flags::OBSOLETE_TABLE | option_flags::OBSOLETE_GEOMETRY;
        self.option_flags = flags | (self.option_flags & retained);
    }

    pub(super) fn texts(&mut self) -> [&mut TextContent; 5] {
        [
            &mut self.file_path,
            &mut self.object_name,
            &mut self.details,
            &mut self.attributes,
            &mut self.relations,
        ]
    }

    /// `true` if the slot holds an object.
    #[must_use]
    pub const fn occupied(&self) -> bool {
        self.id != 0
    }

    /// `true` if the flag is set.
    #[must_use]
    pub const fn has(&self, option_flag: u16) -> bool {
        self.option_flags & option_flag != 0
    }
}

#[cfg(any(target_os = "linux", test))]
impl TableApplication {
    // Expires the record and the geometry when an event is lost.
    pub(in crate::mirror) fn invalidate_per_loss(&mut self) {
        for slot_index in self.slots.iter_mut().filter(|r| r.occupied()) {
            slot_index.invalidate_extents();
            slot_index.option_flags |= option_flags::ALL_OBSOLETE | option_flags::OBSOLETE_TABLE;
            slot_index.late.note_loss();
            // The previous focus is no longer reliable, and `buscar_enfocado` reads the states
            // directly.
            slot_index.states &= !(1_u64 << domain::State::Focused as u8);
        }
    }
}
