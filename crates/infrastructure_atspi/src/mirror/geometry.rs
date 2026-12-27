#[cfg(any(target_os = "linux", test))]
use domain::ObjectId;

#[cfg(any(target_os = "linux", test))]
use super::Mirror;
#[cfg(any(target_os = "linux", test))]
use super::table::option_flags;

// Stores a rectangle in pixels relative to the window.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Extents {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

// Links the query to the slot and geometry current when it is sent.
#[cfg(any(target_os = "linux", test))]
#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) struct ExtentsRevision {
    id: ObjectId,
    revision: u32,
}

#[cfg(any(target_os = "linux", test))]
impl Mirror {
    // Reads the current box of the object.
    pub(crate) fn extents(&self, id: ObjectId) -> Option<Extents> {
        let (_, table, slot_index) = self.locate(id)?;
        let slot = table.slot_index(slot_index)?;
        (!slot.has(option_flags::DEFUNCT | option_flags::MARKER | option_flags::OBSOLETE_GEOMETRY))
            .then_some(slot.extents)
    }

    // Identifies the revision that can complete a new query.
    pub(crate) fn extents_revision(&self, id: ObjectId) -> Option<ExtentsRevision> {
        let (_, table, slot_index) = self.locate(id)?;
        let slot = table.slot_index(slot_index)?;
        (!slot.has(option_flags::DEFUNCT | option_flags::MARKER)).then_some(ExtentsRevision {
            id,
            revision: slot.extents_revision,
        })
    }

    // Discards replies from objects invalidated or evicted during the query.
    pub(crate) fn store_extents(&mut self, source: ExtentsRevision, extents: Extents) -> bool {
        let Some((application, _, slot_index)) = self.locate(source.id) else {
            return false;
        };
        let Some(slot) = self
            .table_and_shared(application)
            .and_then(|(table, _)| table.slot_mut(slot_index))
            .filter(|slot| {
                slot.extents_revision == source.revision
                    && !slot.has(option_flags::DEFUNCT | option_flags::MARKER)
            })
        else {
            return false;
        };
        slot.extents = extents;
        slot.option_flags &= !option_flags::OBSOLETE_GEOMETRY;
        true
    }
}

#[cfg(test)]
mod test_suite {
    use domain::{Role, StateSet};

    use super::*;
    use crate::mirror::{LimitsMirror, interfaces::Interfaces};

    // Registers an object with a full record in the mirror.
    fn register_object(mirror: &mut Mirror, path: &str) -> ObjectId {
        let mut editor = mirror.edit(":1.1", path).unwrap();
        editor.role(Role::TextContent.input_value());
        editor.states(StateSet::default());
        editor.interfaces(Interfaces::default());
        editor.index_card("Texto", "", 0, Some((":1.1", "/org/a11y/atspi/null")));
        editor.id().unwrap()
    }

    // Checks that the loss of events invalidates the box and the pending reply.
    #[test]
    fn event_loss_expires_extents_and_pending_replies() {
        let mut mirror = Mirror::new_item(LimitsMirror::default()).unwrap();
        mirror.register_application(":1.1").unwrap();
        let id = register_object(&mut mirror, "/text");
        let extents = Extents {
            x: 20,
            y: 40,
            width: 300,
            height: 500,
        };
        let source = mirror.extents_revision(id).unwrap();
        assert_eq!(mirror.extents(id), None);
        assert!(mirror.store_extents(source, extents));
        assert_eq!(mirror.extents(id), Some(extents));
        mirror.invalidate_per_loss(Some(":1.1"));
        assert_eq!(mirror.extents(id), None);
        assert!(!mirror.store_extents(source, extents));
        let current = mirror.extents_revision(id).unwrap();
        assert!(mirror.store_extents(current, extents));
        assert_eq!(mirror.extents(id), Some(extents));
    }
}
