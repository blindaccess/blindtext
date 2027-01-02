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

    // Note that the children of an object changed their order, and nobody said how.
    pub(super) fn note_lost_order(&mut self, parent: u32) {
        self.note_new_order(parent);
        let now = self.order_clock;
        if let Some(slot) = self.slot_mut(parent) {
            slot.order_lost = now;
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

    /// Whether nobody knows if an object still goes before or after its siblings. Another child that comes
    /// or leaves moves them all, but does not change which one is first.
    #[must_use]
    pub fn has_lost_order(&self, id: ObjectId) -> bool {
        let Some((_, table, position)) = self.locate(id) else {
            return true;
        };
        let Some(slot) = table.slot_index(position) else {
            return true;
        };
        slot.has(option_flags::OBSOLETE_INDEX)
            || ObjectId::new(slot.parent_node)
                .and_then(|parent| self.locate(parent))
                .and_then(|(_, table, parent)| table.slot_index(parent))
                .is_none_or(|parent| slot.index_known < parent.order_lost)
    }

    /// Whether an object went to another parent, and its application has not said which one.
    #[must_use]
    pub fn parent_is_old(&self, bus: &str, path: &str) -> bool {
        self.id_of(bus, path)
            .and_then(|id| self.locate(id))
            .and_then(|(_, table, slot)| table.slot_index(slot))
            .is_some_and(|slot| slot.has(option_flags::OBSOLETE_PARENT))
    }

    /// Whether the known parent of an object has left the mirror.
    #[must_use]
    pub fn parent_is_gone(&self, bus: &str, path: &str) -> bool {
        self.id_of(bus, path)
            .and_then(|id| self.locate(id))
            .and_then(|(_, table, slot)| table.slot_index(slot))
            .and_then(|slot| ObjectId::new(slot.parent_node))
            .is_some_and(|parent| self.locate(parent).is_none())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use domain::ReferenceObject;

    use crate::test_objects::web_page;
    use crate::{Change, ChangeNotice, sibling_next};

    // After four thousand million changes, a paragraph between two others is still noticed.
    #[test]
    fn a_long_session_still_sees_a_change_of_order() {
        const SENDER: &str = ":1.7";
        let mut mirror = web_page(SENDER, "/page", &["/a", "/b"]);
        for table in mirror.tables.iter_mut().flatten() {
            table.order_clock = u64::from(u32::MAX);
        }
        for (index, path) in (0..).zip(["/a", "/b"]) {
            mirror.edit(SENDER, path).unwrap().item_index(index);
        }
        let [first, second] = ["/a", "/b"].map(|path| mirror.id_of(SENDER, path).unwrap());
        assert_eq!(sibling_next(&mirror, first), Some(second));
        mirror.apply(&ChangeNotice {
            object: ReferenceObject {
                sender: SENDER,
                path: "/page",
            },
            change: Change::Children {
                adds: Some(true),
                child: None,
                index: 1,
            },
        });
        assert_eq!(sibling_next(&mirror, first), None);
    }
}
