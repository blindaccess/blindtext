//! Applies the cache events and signals to the mirror, without querying the application.
//!
//! What the event carries is applied; what it does not carry is marked as stale. None of this
//! reserves memory, except a new text in the arena.

mod action_event;
mod cache_signal;

use domain::ObjectId;
use infrastructure_dbus::{Alternative, Amount, MessageText};

use self::action_event::mark_property_obsolete;
pub(super) use self::action_event::{ActionEvent, states_of_change};
use super::arena::{MAXIMUM_TEXT, crop};
use super::item_set::{Mirror, PATH_NULL};
use super::table::{BIT_DEFUNCT, Field, Shared, TableApplication, UNKNOWN, option_flags};
use crate::event_filter::registry_input;
use crate::input_event::{AtspiEvent, PREFIX_INTERFACE_EVENT, decode_event};
use crate::states::value_of_detail;

/// Interface of the cache signals.
pub const INTERFACE_CACHE: &str = "org.a11y.atspi.Cache";

/// What an event did to the mirror.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// The event does not change anything the mirror stores.
    Ignored,
    /// The application is not registered: it must be registered and its cache loaded.
    ApplicationUnknown,
    /// The object is not in the mirror, or only its path is known.
    ObjectUnknown,
    /// The change was applied to the object.
    Updated(ObjectId),
    /// The event says that something changed without its value, so it is worth asking.
    Stale(ObjectId),
    /// The format exposed by Text on the object changed.
    AttributesTextChanged(ObjectId),
    /// The object was destroyed: it was removed or marked `defunct`.
    DestroyedObject(ObjectId),
    /// The application reported that `GetItems` can now be requested.
    CacheList,
}

/// The `(so)` reference inside a variant.
fn reference_in_variant<'a>(variant: &Alternative<'a>) -> Option<(&'a str, &'a str)> {
    reference_in_value(variant.input_value().ok()?)
}

/// The `(so)` reference of a value already read.
pub(crate) fn reference_in_value(input_value: Amount<'_>) -> Option<(&str, &str)> {
    let Amount::Structure(mut data_fields) = input_value else {
        return None;
    };
    let Amount::StringValue(bus) = data_fields.next()?.ok()? else {
        return None;
    };
    let Amount::DirectoryPath(file_path) = data_fields.next()?.ok()? else {
        return None;
    };
    Some((bus.spoken_text().ok()?, file_path.spoken_text()))
}

// Registry events do not modify the tree of an application.
fn changes_mirror(interface: &str) -> bool {
    interface.starts_with(PREFIX_INTERFACE_EVENT) && !registry_input(interface)
}

impl Mirror {
    /// Applies a signal: the cache signals and the object and window events. Any other is ignored.
    pub fn apply_message(&mut self, correspondence: &MessageText<'_>) -> Effect {
        let Some(interface) = correspondence
            .masthead()
            .data_fields
            .interface
            .and_then(|interface| interface.spoken_text().ok())
        else {
            return Effect::Ignored;
        };
        if changes_mirror(interface) {
            return match decode_event(correspondence) {
                Ok(input_event) => self.apply_event(&input_event),
                Err(_) => Effect::Ignored,
            };
        }
        if interface != INTERFACE_CACHE {
            return Effect::Ignored;
        }
        let member = correspondence
            .masthead()
            .data_fields
            .member
            .and_then(|member| member.spoken_text().ok());
        match member {
            Some("AddAccessible") => self.add_from_signal(correspondence),
            Some("RemoveAccessible") => self.remove_from_signal(correspondence),
            Some("Ready") => Effect::CacheList,
            _ => Effect::Ignored,
        }
    }

    /// Applies an `Object` or `Window` event to the mirror.
    pub fn apply_event(&mut self, input_event: &AtspiEvent<'_>) -> Effect {
        let Some(application_layer) = self.application_layer(input_event.accessible_object.sender)
        else {
            return Effect::ApplicationUnknown;
        };
        let Some(action_event) = ActionEvent::de(input_event) else {
            return Effect::Ignored;
        };
        #[cfg(target_os = "linux")]
        action_event.invalidate_collections(self, application_layer, input_event);
        let Some((table, comp)) = self.table_and_shared(application_layer) else {
            return Effect::ApplicationUnknown;
        };
        let Some(slot_index) = table.look_up(input_event.accessible_object.file_path) else {
            return Effect::ObjectUnknown;
        };
        let Some(accessible_object) = table.slot_index(slot_index) else {
            return Effect::ObjectUnknown;
        };
        let without_card = accessible_object.has(option_flags::MARKER);
        if without_card && !action_event.brings_data() {
            return Effect::ObjectUnknown;
        }
        let effect = Self::apply_action(table, comp, slot_index, action_event, input_event);
        if let Some(slot) = table.slot_mut(slot_index)
            && !matches!(effect, Effect::Ignored | Effect::ObjectUnknown)
        {
            let is_old = matches!(effect, Effect::Stale(_));
            slot.late.note(action_event, input_event, is_old);
        }
        // Its card is still on the way, so nobody can present it yet.
        if without_card {
            return Effect::ObjectUnknown;
        }
        table.tap(slot_index);
        effect
    }

    // Write in the object what the event brings, or mark as old what it does not bring.
    fn apply_action(
        table: &mut TableApplication,
        comp: &mut Shared,
        slot_index: u32,
        action_event: ActionEvent,
        input_event: &AtspiEvent<'_>,
    ) -> Effect {
        let slot = table.slot_index(slot_index);
        let Some(id) = slot.and_then(|slot| ObjectId::new_item(slot.id)) else {
            return Effect::ObjectUnknown;
        };
        match action_event {
            ActionEvent::State => Self::condition_changed(table, slot_index, id, input_event),
            ActionEvent::Destroyed => {
                Self::set_state(table, slot_index, id, BIT_DEFUNCT.trailing_zeros(), true)
            }
            ActionEvent::Invalidate(obsolete_items) => {
                mark_property_obsolete(table, slot_index, id, obsolete_items)
            }
            ActionEvent::AttributesText => Effect::AttributesTextChanged(id),
            ActionEvent::StateFixed(current_status, active_state) => {
                Self::set_state(table, slot_index, id, current_status as u32, active_state)
            }
            ActionEvent::Property => {
                Self::property_changed(table, comp, slot_index, id, input_event)
            }
            ActionEvent::Children => {
                Self::children_changed(table, comp, slot_index, id, input_event)
            }
            ActionEvent::Parent => Self::parent_changed(table, comp, slot_index, id, input_event),
        }
    }

    fn condition_changed(
        table: &mut TableApplication,
        slot_index: u32,
        id: ObjectId,
        input_event: &AtspiEvent<'_>,
    ) -> Effect {
        let Some(input_value) = value_of_detail(input_event.detail) else {
            return mark_property_obsolete(table, slot_index, id, option_flags::OBSOLETE_STATES);
        };
        Self::set_state(table, slot_index, id, input_value, input_event.data1 != 0)
    }

    // Applies a state and expires the box of the destroyed object.
    fn set_state(
        table: &mut TableApplication,
        slot_index: u32,
        id: ObjectId,
        input_value: u32,
        active_state: bool,
    ) -> Effect {
        let Some(r) = table.slot_mut(slot_index) else {
            return Effect::ObjectUnknown;
        };
        let bits = states_of_change(input_value, active_state);
        if active_state {
            r.states |= bits;
        } else {
            r.states &= !bits;
        }
        if bits == BIT_DEFUNCT {
            if active_state {
                r.invalidate_extents();
                r.option_flags |= option_flags::DEFUNCT;
                r.usage_text.set(false);
                return Effect::DestroyedObject(id);
            }
            r.option_flags &= !option_flags::DEFUNCT;
        }
        Effect::Updated(id)
    }

    fn property_changed(
        table: &mut TableApplication,
        comp: &mut Shared,
        slot_index: u32,
        id: ObjectId,
        input_event: &AtspiEvent<'_>,
    ) -> Effect {
        let input_value = input_event.input_value.input_value().ok();
        let (data_field, stale_item) = match input_event.detail {
            "accessible-name" => (Field::Name, option_flags::OBSOLETE_NAME),
            "accessible-description" => (Field::Description, option_flags::OBSOLETE_DESCRIPTION),
            "accessible-role" => {
                // ATK may emit its own numbering. GetRole returns the AT-SPI one.
                return mark_property_obsolete(table, slot_index, id, option_flags::OBSOLETE_ROLE);
            }
            "accessible-parent" => {
                return Self::parent_changed(table, comp, slot_index, id, input_event);
            }
            detail if crate::property_table::field_table(detail).is_some() => {
                return mark_property_obsolete(table, slot_index, id, option_flags::OBSOLETE_TABLE);
            }
            // The value of the control is queried from the provider when it affects focus.
            _ => return Effect::Ignored,
        };
        let stored_value = text_of_property(input_value.as_ref()).is_some_and(|spoken_text| {
            table
                .place_text(
                    slot_index,
                    data_field,
                    crop(spoken_text, MAXIMUM_TEXT).as_bytes(),
                    comp,
                )
                .is_ok()
        });
        if let Some(r) = table.slot_mut(slot_index) {
            if stored_value {
                r.option_flags &= !stale_item;
            } else {
                r.option_flags |= stale_item;
            }
        }
        if stored_value {
            Effect::Updated(id)
        } else {
            Effect::Stale(id)
        }
    }

    // Updates the parent and the validity of the window coordinates.
    fn parent_changed(
        table: &mut TableApplication,
        comp: &mut Shared,
        slot_index: u32,
        id: ObjectId,
        input_event: &AtspiEvent<'_>,
    ) -> Effect {
        let new_instance = reference_in_variant(&input_event.input_value);
        let solved_state = match new_instance {
            Some((_, file_path)) if file_path == PATH_NULL => Some((0, false)),
            Some((bus, file_path)) if bus == table.bus() => table
                .get_or_create(file_path, Some(slot_index), comp)
                .ok()
                .and_then(|(parent_node, _)| table.slot_index(parent_node).map(|p| (p.id, false))),
            // A parent from another bus has no identifier in this table.
            Some(_) => Some((0, true)),
            None => None,
        };
        let Some(r) = table.slot_mut(slot_index) else {
            return Effect::ObjectUnknown;
        };
        let Some((parent_node, external_item)) = solved_state else {
            r.invalidate_extents();
            // it is in another place, and the window before must not be told as its own
            r.leave_siblings();
            r.parent_node = 0;
            r.option_flags |= option_flags::OBSOLETE_PARENT | option_flags::OBSOLETE_INDEX;
            return Effect::Stale(id);
        };
        if r.parent_node != parent_node || r.has(option_flags::PARENT_EXTERNAL) != external_item {
            r.leave_siblings();
        }
        r.parent_node = parent_node;
        r.option_flags &= !(option_flags::OBSOLETE_PARENT | option_flags::PARENT_EXTERNAL);
        if external_item {
            r.option_flags |= option_flags::PARENT_EXTERNAL;
        }
        Effect::Updated(id)
    }

    fn children_changed(
        table: &mut TableApplication,
        comp: &mut Shared,
        slot_index: u32,
        id: ObjectId,
        input_event: &AtspiEvent<'_>,
    ) -> Effect {
        let Some(adds) = action_event::is_addition(input_event.detail) else {
            table.note_new_order(slot_index);
            return Effect::Stale(id);
        };
        let child = reference_in_variant(&input_event.input_value)
            .filter(|(bus, _)| *bus == table.bus())
            .and_then(|(_, file_path)| table.look_up(file_path));
        let change_event = ChangeOfChildren {
            parent_node: id,
            slot_index,
            child,
            item_index: input_event.data1,
            adds,
        };
        adjust_amount(table, &change_event);
        locate_child(table, comp, &change_event);
        Effect::Updated(id)
    }
}

fn text_of_property<'a>(input_value: Option<&Amount<'a>>) -> Option<&'a str> {
    match input_value {
        Some(Amount::StringValue(spoken_text)) => spoken_text.spoken_text().ok(),
        _ => None,
    }
}

/// A `children-changed` already read: from which parent, which child, at which index, and in which
/// direction.
struct ChangeOfChildren {
    parent_node: ObjectId,
    slot_index: u32,
    child: Option<u32>,
    item_index: i32,
    adds: bool,
}

/// Puts the child in its place: on addition it takes the parent and index carried by the event; on
/// removal, if it was a child of this parent, it leaves the mirror.
fn locate_child(table: &mut TableApplication, comp: &mut Shared, change_event: &ChangeOfChildren) {
    let Some(child) = change_event.child else {
        return;
    };
    if change_event.adds {
        if let Some(h) = table.slot_in_order(child) {
            h.set_parent(change_event.parent_node.input_value());
            h.item_index = change_event.item_index.max(UNKNOWN);
            h.option_flags &= !(option_flags::OBSOLETE_PARENT
                | option_flags::OBSOLETE_INDEX
                | option_flags::PARENT_EXTERNAL);
            // an answer that was on its way still says the place of before
            h.late
                .note_data(option_flags::OBSOLETE_PARENT | option_flags::OBSOLETE_INDEX);
        }
    } else if table
        .slot_index(child)
        .is_some_and(|h| h.parent_node == change_event.parent_node.input_value())
    {
        table.remove_from(child, comp);
    }
}

/// Adjusts the child count of the parent: an addition adds only if the child was not counted, and a
/// removal subtracts only if it was.
///
/// The child already known as a child of this parent is already counted in `hijos`: some toolkits
/// announce the addition of an accessible that the cache already has, and adding it again inflates
/// the total (the position said "one of four" in a list of three). In every case the parent is left
/// with stale children, because the order of the siblings changed.
fn adjust_amount(table: &mut TableApplication, change_event: &ChangeOfChildren) {
    let counted = change_event
        .child
        .and_then(|child| table.slot_index(child))
        .is_some_and(|h| h.parent_node == change_event.parent_node.input_value());
    let Some(r) = table.slot_mut(change_event.slot_index) else {
        return;
    };
    if r.children != UNKNOWN && change_event.adds != counted {
        r.children = if change_event.adds {
            r.children.saturating_add(1)
        } else {
            r.children.saturating_sub(1).max(0)
        };
    }
    table.note_new_order(change_event.slot_index);
}
