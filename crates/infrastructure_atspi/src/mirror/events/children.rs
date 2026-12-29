//! The children that a container says it has gained or lost.

use domain::ObjectId;

use super::super::table::{Shared, TableApplication, UNKNOWN, option_flags};
use super::{Effect, action_event, reference_in_variant};
use crate::input_event::AtspiEvent;

// Apply a `children-changed` to the container and to its child.
pub(super) fn children_changed(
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
            // without a place in the event, the application has to be asked for it
            if h.item_index == UNKNOWN {
                h.option_flags |= option_flags::OBSOLETE_INDEX;
            }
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
/// The child already known as a child of this parent is already counted in `children`: some toolkits
/// announce the addition of an accessible that the cache already has, and adding it again inflates
/// the total (the position said "one of four" in a list of three). Nobody knows whether a child that
/// leaves without having been seen was counted, so the count is unknown until it is asked. In every
/// case the parent is left with stale children, because the order of the siblings changed.
fn adjust_amount(table: &mut TableApplication, change_event: &ChangeOfChildren) {
    let counted = change_event
        .child
        .and_then(|child| table.slot_index(child))
        .is_some_and(|h| h.parent_node == change_event.parent_node.input_value());
    let Some(r) = table.slot_mut(change_event.slot_index) else {
        return;
    };
    if r.children != UNKNOWN {
        r.children = match (change_event.adds, counted) {
            (true, false) => r.children.saturating_add(1),
            (true, true) => r.children,
            (false, true) => r.children.saturating_sub(1).max(0),
            (false, false) => UNKNOWN,
        };
    }
    table.note_new_order(change_event.slot_index);
}
