//! Applies to the mirror what an application says that has changed, without asking it anything.
//!
//! What the change carries is applied; what it does not carry is marked as stale. None of this
//! reserves memory, except a new text in the arena.

mod children;

use domain::{ObjectId, ReferenceObject, State};

use super::arena::{MAXIMUM_TEXT, crop};
use super::change::{Change, ChangeNotice, Effect, ObjectText};
use super::item_set::{Mirror, PATH_NULL};
use super::table::{BIT_DEFUNCT, Field, Shared, TableApplication, UNKNOWN};
use crate::option_flags;

/// The object that changes, in its table.
#[derive(Clone, Copy)]
struct Place {
    slot_index: u32,
    id: ObjectId,
}

/// The states that change with one, as bits. Firefox marks a page as busy and as stale while it
/// loads, and only tells when it is not busy any more.
pub(super) fn states_of_change(state: u32, is_active: bool) -> u64 {
    let bit = 1_u64.checked_shl(state).unwrap_or(0);
    if !is_active && state == State::Busy as u32 {
        return bit | 1 << State::Stale as u32;
    }
    bit
}

// Tell whether the change says how an object is now, which is worth keeping before its card comes.
const fn brings_data(change: Change<'_>) -> bool {
    match change {
        // Older attributes than an event may be on their way too.
        Change::Old(old) => {
            old & (option_flags::OBSOLETE_ATTRIBUTES | option_flags::OBSOLETE_TABLE) != 0
        }
        Change::TextFormat => false,
        _ => true,
    }
}

// Marks the data that must be queried again.
fn mark_old(table: &mut TableApplication, place: Place, old: u16) -> Effect {
    let Some(slot) = table.slot_mut(place.slot_index) else {
        return Effect::ObjectUnknown;
    };
    if old & option_flags::OBSOLETE_CHILDREN != 0 {
        slot.children = UNKNOWN;
    }
    if old & option_flags::OBSOLETE_GEOMETRY != 0 {
        slot.invalidate_extents();
    }
    slot.option_flags |= old;
    Effect::Stale(place.id)
}

impl Mirror {
    /// Applies a change of an object to the mirror.
    pub fn apply(&mut self, notice: &ChangeNotice<'_>) -> Effect {
        let Some(application_layer) = self.application_layer(notice.object.sender) else {
            return Effect::ApplicationUnknown;
        };
        self.expire_collections(application_layer, notice);
        let Some((table, comp)) = self.table_and_shared(application_layer) else {
            return Effect::ApplicationUnknown;
        };
        let Some(slot_index) = table.look_up(notice.object.file_path) else {
            return Effect::ObjectUnknown;
        };
        let Some(slot) = table.slot_index(slot_index) else {
            return Effect::ObjectUnknown;
        };
        let without_card = slot.has(option_flags::MARKER);
        if without_card && !brings_data(notice.change) {
            return Effect::ObjectUnknown;
        }
        let Some(id) = ObjectId::new(slot.id) else {
            return Effect::ObjectUnknown;
        };
        let effect = apply_change(table, comp, Place { slot_index, id }, notice.change);
        if let Some(slot) = table.slot_mut(slot_index)
            && !matches!(effect, Effect::Ignored | Effect::ObjectUnknown)
        {
            let is_old = matches!(effect, Effect::Stale(_));
            slot.late.note(notice.change, is_old);
        }
        // Its card is still on the way, so nobody can present it yet.
        if without_card {
            return Effect::ObjectUnknown;
        }
        table.tap(slot_index);
        effect
    }

    // Expire the lists of a document when the change moves an object in or out of them.
    fn expire_collections(&mut self, application: super::ApplicationId, notice: &ChangeNotice<'_>) {
        let expires = match notice.change {
            Change::Children { .. } | Change::Destroyed => true,
            // Providers announce the parent of every object they expose for the first time.
            Change::Role | Change::Parent(_) => self
                .id_of(notice.object.sender, notice.object.file_path)
                .is_some(),
            Change::State { state, .. } => {
                let moves = [State::Obsolete, State::Stale, State::Visible];
                moves.iter().any(|moved| state == Some(*moved as u32))
            }
            Change::Old(old) => old & option_flags::OBSOLETE_CHILDREN != 0,
            _ => false,
        };
        if expires {
            self.document_collection.invalidate(application);
        }
    }
}

// Write in the object what the change brings, or mark as old what it does not bring.
fn apply_change(
    table: &mut TableApplication,
    comp: &mut Shared,
    place: Place,
    change: Change<'_>,
) -> Effect {
    match change {
        Change::State {
            state: Some(state),
            is_active,
        } => set_state(table, place, state, is_active),
        Change::State { state: None, .. } => mark_old(table, place, option_flags::OBSOLETE_STATES),
        Change::Destroyed => set_state(table, place, BIT_DEFUNCT.trailing_zeros(), true),
        Change::Text { field, text } => set_text(table, comp, place, (field, text)),
        Change::Role => mark_old(table, place, option_flags::OBSOLETE_ROLE),
        Change::Parent(parent) => set_parent(table, comp, place, parent),
        Change::Children { adds, child, index } => {
            children::change_children(table, comp, place, (adds, child, index))
        }
        Change::TextFormat => Effect::AttributesTextChanged(place.id),
        Change::Old(old) => mark_old(table, place, old),
        // The value of the control is queried from the provider when it affects focus.
        Change::Unkept => Effect::Ignored,
    }
}

// Applies a state and expires the box of the destroyed object.
fn set_state(table: &mut TableApplication, place: Place, state: u32, is_active: bool) -> Effect {
    let Some(r) = table.slot_mut(place.slot_index) else {
        return Effect::ObjectUnknown;
    };
    let bits = states_of_change(state, is_active);
    if is_active {
        r.states |= bits;
    } else {
        r.states &= !bits;
    }
    if bits == BIT_DEFUNCT {
        if is_active {
            r.invalidate_extents();
            r.option_flags |= option_flags::DEFUNCT;
            r.usage_text.set(false);
            return Effect::DestroyedObject(place.id);
        }
        r.option_flags &= !option_flags::DEFUNCT;
    }
    Effect::Updated(place.id)
}

// Keep another name or description, or mark it as old if it did not come or does not fit.
fn set_text(
    table: &mut TableApplication,
    comp: &mut Shared,
    place: Place,
    (field, text): (ObjectText, Option<&str>),
) -> Effect {
    let (field, old) = match field {
        ObjectText::Name => (Field::Name, option_flags::OBSOLETE_NAME),
        ObjectText::Description => (Field::Description, option_flags::OBSOLETE_DESCRIPTION),
    };
    let is_kept = text.is_some_and(|text| {
        let text = crop(text, MAXIMUM_TEXT).as_bytes();
        table
            .place_text(place.slot_index, field, text, comp)
            .is_ok()
    });
    if let Some(r) = table.slot_mut(place.slot_index) {
        if is_kept {
            r.option_flags &= !old;
        } else {
            r.option_flags |= old;
        }
    }
    if is_kept {
        Effect::Updated(place.id)
    } else {
        Effect::Stale(place.id)
    }
}

// Updates the parent and the validity of the window coordinates.
fn set_parent(
    table: &mut TableApplication,
    comp: &mut Shared,
    place: Place,
    parent: Option<ReferenceObject<'_>>,
) -> Effect {
    let solved_state = match parent {
        Some(parent) if parent.file_path == PATH_NULL => Some((0, false)),
        Some(parent) if parent.sender == table.bus() => table
            .get_or_create(parent.file_path, Some(place.slot_index), comp)
            .ok()
            .and_then(|(parent_node, _)| table.slot_index(parent_node).map(|p| (p.id, false))),
        // A parent from another bus has no identifier in this table.
        Some(_) => Some((0, true)),
        None => None,
    };
    let Some(r) = table.slot_mut(place.slot_index) else {
        return Effect::ObjectUnknown;
    };
    let Some((parent_node, external_item)) = solved_state else {
        r.invalidate_extents();
        // it is in another place, and the window before must not be told as its own
        r.leave_siblings();
        r.parent_node = 0;
        r.option_flags |= option_flags::OBSOLETE_PARENT | option_flags::OBSOLETE_INDEX;
        return Effect::Stale(place.id);
    };
    if r.parent_node != parent_node || r.has(option_flags::PARENT_EXTERNAL) != external_item {
        r.leave_siblings();
    }
    r.parent_node = parent_node;
    r.option_flags &= !(option_flags::OBSOLETE_PARENT | option_flags::PARENT_EXTERNAL);
    if external_item {
        r.option_flags |= option_flags::PARENT_EXTERNAL;
    }
    Effect::Updated(place.id)
}
