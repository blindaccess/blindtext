//! The whole card of an object, as an application gives it, and how it is kept.

use domain::Role;
use domain::{ObjectId, ReferenceObject, StateSet};

use super::arena::{MAXIMUM_TEXT, crop};
use super::change::Effect;
use super::error::ErrorMirror;
use super::indexed_roles::is_indexed;
use super::interfaces::Interfaces;
use super::item_set::{Mirror, PATH_NULL, PATH_ROOT};
use super::table::{BIT_DEFUNCT, Field, Shared, TableApplication, UNKNOWN};
use crate::option_flags;

/// Everything that an application says of an object at once.
#[derive(Clone, Copy, Debug)]
pub struct ObjectCard<'a> {
    pub object: ReferenceObject<'a>,
    pub parent: ReferenceObject<'a>,
    /// Its place among its siblings, if it is known.
    pub index: Option<i32>,
    /// How many children it has. A negative number says that nobody knows.
    pub children: i32,
    pub interfaces: Interfaces,
    pub name: &'a str,
    pub description: &'a str,
    pub role: u32,
    /// Its states, if they could be read.
    pub states: Option<StateSet>,
}

/// Keeps the texts of a cached object, and gives the flags of the ones that do not fit: they stay
/// unknown, and the mirror goes on.
fn place_texts(
    table: &mut TableApplication,
    slot_index: u32,
    card: &ObjectCard<'_>,
    shared: &mut Shared,
) -> u16 {
    [
        (Field::Name, card.name, option_flags::OBSOLETE_NAME),
        (
            Field::Description,
            card.description,
            option_flags::OBSOLETE_DESCRIPTION,
        ),
    ]
    .into_iter()
    .filter_map(|(field, text, flag)| {
        let text = crop(text, MAXIMUM_TEXT).as_bytes();
        let placed = table.place_text(slot_index, field, text, shared);
        placed.is_err().then_some(flag)
    })
    .fold(0, std::ops::BitOr::bitor)
}

// Give the identifier of the parent of an object, and the flags that tell what is known of it. Only
// the ones of the same bus have an identifier.
fn parent_of(
    table: &mut TableApplication,
    slot_index: u32,
    parent: ReferenceObject<'_>,
    shared: &mut Shared,
) -> (u32, u16) {
    if parent.file_path == PATH_NULL {
        return (0, 0);
    }
    if parent.sender != table.bus() {
        return (0, option_flags::PARENT_EXTERNAL);
    }
    // Without room for its parent, the object is still worth keeping.
    let Ok((parent, _)) = table.get_or_create(parent.file_path, Some(slot_index), shared) else {
        return (0, option_flags::OBSOLETE_PARENT);
    };
    (table.slot_index(parent).map_or(0, |slot| slot.id), 0)
}

impl Mirror {
    /// Stores the card of an object. If the object was already there, or was only known as the parent of
    /// another, it completes its record; the identifier does not change.
    ///
    /// # Errors
    /// The application is not registered, or there is no room even by evicting.
    pub fn add_card(&mut self, card: &ObjectCard<'_>) -> Result<ObjectId, ErrorMirror> {
        let application_layer = self
            .application_layer(card.object.sender)
            .ok_or(ErrorMirror::ApplicationUnknown)?;
        let (table, comp) = self
            .table_and_shared(application_layer)
            .ok_or(ErrorMirror::ApplicationUnknown)?;
        let file_path = card.object.file_path;
        let (slot_index, _) = table.get_or_create(file_path, None, comp)?;
        let (parent_node, parent_flags) = parent_of(table, slot_index, card.parent, comp);
        let when = |applies: bool, flag: u16| if applies { flag } else { 0 };
        let stale_items = parent_flags
            | option_flags::OBSOLETE_ATTRIBUTES
            | option_flags::OBSOLETE_RELATIONS
            | when(card.states.is_none(), option_flags::OBSOLETE_STATES)
            | place_texts(table, slot_index, card, comp);
        let r = table
            .slot_in_order(slot_index)
            .ok_or(ErrorMirror::WithoutSpace)?;
        r.take_role(card.role);
        if let Some(states) = card.states {
            r.states = states.bits();
        }
        r.set_parent(parent_node);
        let known = |number: i32| if number >= 0 { number } else { UNKNOWN };
        r.item_index = card.index.map_or(UNKNOWN, known);
        r.children = known(card.children);
        r.interfaces = card.interfaces.bits();
        r.set_cache_flags(
            stale_items
                | when(file_path == PATH_ROOT, option_flags::ROOT)
                | when(r.states & BIT_DEFUNCT != 0, option_flags::DEFUNCT),
        );
        r.usage_text.set(true);
        ObjectId::new(r.id).ok_or(ErrorMirror::WithoutSpace)
    }

    /// Stores the card of an object that the application has just added, which is newer than the answers
    /// that are on their way.
    pub fn add_new_card(&mut self, card: &ObjectCard<'_>) -> Effect {
        let ReferenceObject {
            sender: bus,
            file_path: path,
        } = card.object;
        let place = self.known_place(bus, path);
        match self.add_card(card) {
            Ok(id) => {
                self.note_card(bus, path);
                if let Some(application) = self.application_of(id) {
                    let role = Role::from_value(card.role);
                    self.document_collection
                        .note_new_object(application, id, role);
                    // what is inside a container that moves changes its place too
                    let has_moved = place.is_some() && place != self.known_place(bus, path);
                    if has_moved {
                        // and a list of the document may lack it, also if it was empty
                        self.document_collection.invalidate(application);
                    }
                    if has_moved || is_indexed(role) {
                        self.document_collection.note_addition(application);
                    }
                }
                Effect::Updated(id)
            }
            Err(ErrorMirror::ApplicationUnknown) => Effect::ApplicationUnknown,
            Err(_) => Effect::Ignored,
        }
    }

    // Note that the card of a new object is newer than the answers that are on their way.
    fn note_card(&mut self, bus: &str, path: &str) {
        let Some((table, _)) = self
            .application_layer(bus)
            .and_then(|application| self.table_and_shared(application))
        else {
            return;
        };
        if let Some(slot) = table.look_up(path).and_then(|slot| table.slot_mut(slot)) {
            slot.note_card();
        }
    }

    // The parent and the index of an object whose card is known.
    fn known_place(&self, bus: &str, path: &str) -> Option<(u32, i32)> {
        self.slot_of(bus, path)
            .filter(|slot| !slot.has(option_flags::MARKER))
            .map(|slot| (slot.parent_node, slot.item_index))
    }

    /// Removes an object. Returns its identifier if it was there.
    pub fn remove_object(&mut self, bus: &str, file_path: &str) -> Option<ObjectId> {
        let application_layer = self.application_layer(bus)?;
        let (table, comp) = self.table_and_shared(application_layer)?;
        let slot_index = table.look_up(file_path)?;
        let id = table.remove_from(slot_index, comp)?;
        ObjectId::new(id)
    }
}
