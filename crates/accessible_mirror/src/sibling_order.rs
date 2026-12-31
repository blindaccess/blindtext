//! Which objects still know their parent and their place among its children.
//!
//! A change in the children of an object does not touch the others, because a page may send
//! thousands of them. Each index remembers when it was learned instead.

use domain::ObjectId;

use super::Mirror;
use super::table::{Slot, TableApplication};
use crate::option_flags;

impl TableApplication {
    // Note that the children of an object are no longer in the order that was known.
    pub(super) fn note_new_order(&mut self, parent: u32) {
        self.order_clock = self.order_clock.saturating_add(1);
        let now = self.order_clock;
        if let Some(slot) = self.slot_mut(parent) {
            slot.children_changed = now;
            slot.option_flags |= option_flags::OBSOLETE_CHILDREN;
        }
    }

    // Give the slot of an object whose index is about to be written.
    pub(super) fn slot_in_order(&mut self, position: u32) -> Option<&mut Slot> {
        let now = self.order_clock;
        let slot = self.slot_mut(position)?;
        slot.index_known = now;
        Some(slot)
    }
}

impl Mirror {
    // Give the place of an object among its siblings, if it is still good.
    pub(super) fn known_index(&self, slot: &Slot) -> Option<i32> {
        const UNKNOWN_PLACE: u16 = option_flags::MARKER
            | option_flags::DEFUNCT
            | option_flags::OBSOLETE_PARENT
            | option_flags::OBSOLETE_INDEX;
        let known = !slot.has(UNKNOWN_PLACE) && slot.parent_node != 0 && slot.item_index >= 0;
        (known && !self.index_outdated(slot)).then_some(slot.item_index)
    }

    // Tell whether the siblings changed their order after this index was learned.
    pub(super) fn index_outdated(&self, slot: &Slot) -> bool {
        let Some(parent) = ObjectId::new(slot.parent_node) else {
            return false;
        };
        // what the parent knew of the order went away with it
        self.locate(parent).is_none_or(|(_, table, position)| {
            slot.index_known < table.order_clock
                && table
                    .slot_index(position)
                    .is_some_and(|parent| slot.index_known < parent.children_changed)
        })
    }

    /// Whether an object went to another parent, and its application has not said which one.
    #[must_use]
    pub fn parent_is_old(&self, bus: &str, file_path: &str) -> bool {
        self.id_of(bus, file_path)
            .and_then(|id| self.locate(id))
            .and_then(|(_, table, slot)| table.slot_index(slot))
            .is_some_and(|slot| slot.has(option_flags::OBSOLETE_PARENT))
    }

    /// Whether the known parent of an object has left the mirror.
    #[must_use]
    pub fn parent_is_gone(&self, bus: &str, file_path: &str) -> bool {
        self.id_of(bus, file_path)
            .and_then(|id| self.locate(id))
            .and_then(|(_, table, slot)| table.slot_index(slot))
            .and_then(|slot| ObjectId::new(slot.parent_node))
            .is_some_and(|parent| self.locate(parent).is_none())
    }
}
