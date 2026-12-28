//! Fill the mirror from `Cache.GetItems` and keep it with `AddAccessible` and `RemoveAccessible`.

use domain::ObjectId;
use infrastructure_dbus::Amount;

use super::arena::{MAXIMUM_TEXT, crop};
use super::error::ErrorMirror;
use super::interfaces::Interfaces;
use super::item_set::{Mirror, PATH_NULL, PATH_ROOT};
use super::table::{BIT_DEFUNCT, Field, Shared, TableApplication, UNKNOWN, option_flags};
use crate::cache::{ElementCache, ErrorCache, ItemsCache};

/// What happened when loading a `GetItems` reply.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SummaryLoad {
    /// objetos guardados.
    pub imported: usize,
    /// Objects of another bus name, which are not stored in this application's table.
    pub foreign: usize,
    /// Elements that could not be read or stored.
    pub malformed_state: usize,
    /// The read was cut off by a malformed body.
    pub cut_operation: bool,
}

/// Keeps the texts of a cached object, and gives the flags of the ones that do not fit: they stay
/// unknown, and the mirror goes on.
fn place_texts(
    table: &mut TableApplication,
    slot_index: u32,
    element: &ElementCache<'_>,
    shared: &mut Shared,
) -> u16 {
    [
        (
            Field::Name,
            element.object_name,
            option_flags::OBSOLETE_NAME,
        ),
        (
            Field::Description,
            element.details,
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

// Give the identifier of the parent of an element, and the flags that tell what is known of it. Only
// the ones of the same bus have an identifier.
fn parent_of(
    table: &mut TableApplication,
    slot_index: u32,
    element: &ElementCache<'_>,
    shared: &mut Shared,
) -> (u32, u16) {
    let path = element.parent_node.file_path.spoken_text();
    if path == PATH_NULL {
        return (0, 0);
    }
    if element.parent_node.name_bus != table.bus() {
        return (0, option_flags::PARENT_EXTERNAL);
    }
    // Without room for its parent, the object is still worth keeping.
    let Ok((parent, _)) = table.get_or_create(path, Some(slot_index), shared) else {
        return (0, option_flags::OBSOLETE_PARENT);
    };
    (table.slot_index(parent).map_or(0, |slot| slot.id), 0)
}

impl Mirror {
    /// Stores a cache element. If the object was already there, or was only known as the parent of
    /// another, it completes its record; the identifier does not change.
    ///
    /// # Errors
    /// The application is not registered, or there is no room even by evicting.
    pub fn add_element(&mut self, element: &ElementCache<'_>) -> Result<ObjectId, ErrorMirror> {
        let application_layer = self
            .application_layer(element.reference.name_bus)
            .ok_or(ErrorMirror::ApplicationUnknown)?;
        let states = element.set_states().ok();
        let mut interfaces = Interfaces::default();
        for interface in element.interfaces.clone() {
            if let Ok(Amount::StringValue(object_name)) = interface
                && let Ok(object_name) = object_name.spoken_text()
            {
                interfaces.add_to_end(object_name);
            }
        }
        let (table, comp) = self
            .table_and_shared(application_layer)
            .ok_or(ErrorMirror::ApplicationUnknown)?;
        let file_path = element.reference.file_path.spoken_text();
        let (slot_index, _) = table.get_or_create(file_path, None, comp)?;
        let (parent_node, parent_flags) = parent_of(table, slot_index, element, comp);
        let mut stale_items =
            parent_flags | option_flags::OBSOLETE_ATTRIBUTES | option_flags::OBSOLETE_RELATIONS;
        if states.is_none() {
            stale_items |= option_flags::OBSOLETE_STATES;
        }
        stale_items |= place_texts(table, slot_index, element, comp);
        let r = table
            .slot_in_order(slot_index)
            .ok_or(ErrorMirror::WithoutSpace)?;
        // An answer that is still on its way may give the role that it had before.
        if r.role != element.role {
            r.role = element.role;
            r.late.note_data(option_flags::OBSOLETE_ROLE);
        }
        if let Some(states) = states {
            r.states = states.bits();
        }
        r.set_parent(parent_node);
        r.item_index = element
            .index_in_parent
            .filter(|i| *i >= 0)
            .unwrap_or(UNKNOWN);
        r.children = if element.amount_children >= 0 {
            element.amount_children
        } else {
            UNKNOWN
        };
        r.interfaces = interfaces.bits();
        let when = |applies: bool, flag: u16| if applies { flag } else { 0 };
        r.set_cache_flags(
            stale_items
                | when(file_path == PATH_ROOT, option_flags::ROOT)
                | when(r.states & BIT_DEFUNCT != 0, option_flags::DEFUNCT),
        );
        r.usage_text.set(true);
        ObjectId::new_item(r.id).ok_or(ErrorMirror::WithoutSpace)
    }

    /// Loads a whole `GetItems` reply from application `bus`. Objects of another bus name are
    /// counted and skipped.
    ///
    /// # Errors
    /// The application is not registered.
    pub fn load_items(
        &mut self,
        bus: &str,
        items: ItemsCache<'_>,
    ) -> Result<SummaryLoad, ErrorMirror> {
        self.application_layer(bus)
            .ok_or(ErrorMirror::ApplicationUnknown)?;
        let mut summary = SummaryLoad::default();
        for element in items {
            match element {
                Ok(element) if element.reference.name_bus != bus => summary.foreign += 1,
                Ok(element) => match self.add_element(&element) {
                    Ok(_) => summary.imported += 1,
                    Err(_) => summary.malformed_state += 1,
                },
                Err(ErrorCache::Cable(_)) => {
                    summary.cut_operation = true;
                    break;
                }
                Err(_) => summary.malformed_state += 1,
            }
        }
        Ok(summary)
    }

    /// Removes an object (`RemoveAccessible`). Returns its identifier if it was there.
    pub fn remove_object(&mut self, bus: &str, file_path: &str) -> Option<ObjectId> {
        self.note_private_departure(bus, file_path);
        let application_layer = self.application_layer(bus)?;
        let (table, comp) = self.table_and_shared(application_layer)?;
        let slot_index = table.look_up(file_path)?;
        let id = table.remove_from(slot_index, comp)?;
        ObjectId::new_item(id)
    }
}
