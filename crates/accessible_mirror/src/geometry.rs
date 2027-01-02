use domain::ObjectId;

use super::Mirror;
use crate::navigation_target::desktop_window;
use crate::option_flags;

// Stores a rectangle in pixels relative to the window.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Extents {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Links the query to the slot and geometry current when it is sent.
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct ExtentsRevision {
    id: ObjectId,
    revision: u32,
    window: Option<ObjectId>,
}

impl Mirror {
    // Tell whether the window of a box is not any more the one of its object, which may hang from
    // something that went to another window.
    fn has_changed_window(&self, id: ObjectId, window: Option<ObjectId>) -> bool {
        window.is_some() && desktop_window(self, id) != window
    }

    /// Reads the current box of the object.
    #[must_use]
    pub fn extents(&self, id: ObjectId) -> Option<Extents> {
        let (_, table, slot_index) = self.locate(id)?;
        let slot = table.slot_index(slot_index)?;
        let is_old = slot
            .has(option_flags::DEFUNCT | option_flags::MARKER | option_flags::OBSOLETE_GEOMETRY)
            || self.has_changed_window(id, slot.extents_window);
        (!is_old).then_some(slot.extents)
    }

    /// Identifies the revision that can complete a new query.
    #[must_use]
    pub fn extents_revision(&self, id: ObjectId) -> Option<ExtentsRevision> {
        let (_, table, slot_index) = self.locate(id)?;
        let slot = table.slot_index(slot_index)?;
        (!slot.has(option_flags::DEFUNCT | option_flags::MARKER)).then_some(ExtentsRevision {
            id,
            revision: slot.extents_revision,
            window: desktop_window(self, id),
        })
    }

    /// Discards replies from objects invalidated or evicted during the query.
    pub fn store_extents(&mut self, source: ExtentsRevision, extents: Extents) -> bool {
        if self.has_changed_window(source.id, source.window) {
            return false;
        }
        let window = desktop_window(self, source.id);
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
        (slot.extents, slot.extents_window) = (extents, window);
        slot.option_flags &= !option_flags::OBSOLETE_GEOMETRY;
        true
    }
}

#[cfg(test)]
mod test_suite {
    use domain::{ReferenceObject, Role, StateSet};

    use super::*;
    use crate::{Change, ChangeNotice, LimitsMirror, interfaces::Interfaces};

    // Registers an object with a full record in the mirror.
    fn register_object(mirror: &mut Mirror, path: &str) -> ObjectId {
        let mut editor = mirror.edit(":1.1", path).unwrap();
        editor.role(Role::TextContent.number());
        editor.states(StateSet::default());
        editor.interfaces(Interfaces::default());
        editor.index_card("Texto", "", 0, Some((":1.1", "/org/a11y/atspi/null")));
        editor.id().unwrap()
    }

    // The boxes inside a panel are measured from its window, so they are not good in another one.
    #[test]
    fn a_panel_in_another_window_leaves_the_boxes_inside_it() {
        const BUS: &str = ":1.1";
        let mut mirror = Mirror::new(LimitsMirror::default()).unwrap();
        mirror.register_application(BUS).unwrap();
        for (path, parent, role) in [
            ("/root", "/registry", Role::ApplicationInstance),
            ("/one", "/root", Role::Pane),
            ("/two", "/root", Role::Pane),
            ("/box", "/one", Role::Panel),
            ("/panel", "/one", Role::Panel),
            ("/text", "/panel", Role::TextContent),
        ] {
            register_object(&mut mirror, path);
            let mut editor = mirror.edit(BUS, path).unwrap();
            editor.index_card("", "", 0, Some((BUS, parent)));
            editor.role(role.number());
        }
        let text = mirror.id_of(BUS, "/text").unwrap();
        let extents = Extents::default();
        let first = mirror.extents_revision(text).unwrap();
        assert!(mirror.store_extents(first, extents));
        for (parent, is_kept) in [("/box", true), ("/two", false)] {
            let late = mirror.extents_revision(text).unwrap();
            let parent = ReferenceObject {
                sender: BUS,
                path: parent,
            };
            mirror.apply(&ChangeNotice {
                object: ReferenceObject {
                    sender: BUS,
                    path: "/panel",
                },
                change: Change::Parent(Some(parent)),
            });
            assert_eq!(mirror.extents(text).is_some(), is_kept);
            assert_eq!(mirror.store_extents(late, extents), is_kept);
        }
        let current = mirror.extents_revision(text).unwrap();
        assert!(mirror.store_extents(current, extents) && mirror.extents(text).is_some());
    }

    // Checks that the loss of events invalidates the box and the pending reply.
    #[test]
    fn event_loss_expires_extents_and_pending_replies() {
        let mut mirror = Mirror::new(LimitsMirror::default()).unwrap();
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
