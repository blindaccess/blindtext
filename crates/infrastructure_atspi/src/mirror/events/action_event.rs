//! Translates known signals into actions on the mirror.

use domain::{ObjectId, State};

use super::super::table::UNKNOWN;
use super::{Effect, TableApplication, option_flags};
use crate::input_event::{AtspiEvent, changes_geometry_terminal};

#[derive(Clone, Copy)]
pub(in crate::mirror) enum ActionEvent {
    State,
    Property,
    Children,
    Parent,
    Invalidate(u16),
    AttributesText,
    StateFixed(State, bool),
    Destroyed,
}

/// The states that change with one, as bits. Firefox marks a page as busy and as stale while it
/// loads, and only tells when it is not busy any more.
pub(in crate::mirror) fn states_of_change(state: u32, is_active: bool) -> u64 {
    let bit = 1_u64.checked_shl(state).unwrap_or(0);
    if !is_active && state == State::Busy as u32 {
        return bit | 1 << State::Stale as u32;
    }
    bit
}

// Marks the data that must be queried again.
pub(super) fn mark_property_obsolete(
    table: &mut TableApplication,
    slot_index: u32,
    id: ObjectId,
    option_flag: u16,
) -> Effect {
    let Some(slot) = table.slot_mut(slot_index) else {
        return Effect::ObjectUnknown;
    };
    if option_flag & option_flags::OBSOLETE_CHILDREN != 0 {
        slot.children = UNKNOWN;
    }
    if option_flag & option_flags::OBSOLETE_GEOMETRY != 0 {
        slot.invalidate_extents();
    }
    slot.option_flags |= option_flag;
    Effect::Stale(id)
}

impl ActionEvent {
    // Expires the results when the signal changes membership in the tree.
    #[cfg(target_os = "linux")]
    pub(super) fn invalidate_collections(
        self,
        mirror: &mut super::Mirror,
        application: crate::mirror::ApplicationId,
        event: &AtspiEvent<'_>,
    ) {
        let changed = match self {
            Self::Children | Self::Parent | Self::Destroyed => true,
            // Providers announce the parent of every object they expose for the first time.
            Self::Property => {
                matches!(event.detail, "accessible-role" | "accessible-parent")
                    && mirror
                        .id_of(
                            event.accessible_object.sender,
                            event.accessible_object.file_path,
                        )
                        .is_some()
            }
            Self::State => matches!(event.detail, "defunct" | "stale" | "visible"),
            Self::Invalidate(flags) => flags & option_flags::OBSOLETE_CHILDREN != 0,
            _ => false,
        };
        if changed {
            mirror.document_collection.invalidate(application);
        }
    }

    // Tell whether the event says how an object is now, which is worth keeping before its card comes.
    pub(super) const fn brings_data(self) -> bool {
        // Older attributes than an event may be on their way too.
        if let Self::Invalidate(old) = self {
            return old & option_flags::OBSOLETE_ATTRIBUTES != 0;
        }
        matches!(
            self,
            Self::State
                | Self::StateFixed(..)
                | Self::Destroyed
                | Self::Property
                | Self::Parent
                | Self::Children
        )
    }

    pub(super) fn of(input_event: &AtspiEvent<'_>) -> Option<Self> {
        match input_event.class_kind {
            "Object" => Self::accessible_object(input_event.value_type),
            "Window" => Self::pane(input_event.value_type),
            "Document" => Self::document_value(input_event.value_type),
            "Terminal" if changes_geometry_terminal(input_event.value_type) => {
                Some(Self::Invalidate(option_flags::OBSOLETE_GEOMETRY))
            }
            _ => None,
        }
    }

    fn accessible_object(value_type: &str) -> Option<Self> {
        Some(match value_type {
            "StateChanged" => Self::State,
            "PropertyChange" => Self::Property,
            "ChildrenChanged" => Self::Children,
            "AttributesChanged" => Self::Invalidate(option_flags::OBSOLETE_ATTRIBUTES),
            "BoundsChanged" | "TextBoundsChanged" => {
                Self::Invalidate(option_flags::OBSOLETE_GEOMETRY)
            }
            "TextAttributesChanged" => Self::AttributesText,
            _ => return None,
        })
    }

    fn pane(value_type: &str) -> Option<Self> {
        Some(match value_type {
            "PropertyChange" => Self::Property,
            "Restyle" => Self::Invalidate(option_flags::OBSOLETE_ATTRIBUTES),
            // Stacking and shading change what the window covers and shows.
            "Move" | "Resize" | "Shade" | "Unshade" | "uUshade" | "Raise" | "Lower" => {
                Self::Invalidate(option_flags::OBSOLETE_GEOMETRY)
            }
            "Reparent" => Self::Parent,
            "Close" | "Destroy" => Self::Destroyed,
            "Minimize" => Self::StateFixed(State::Minimized, true),
            "Maximize" | "Restore" => Self::StateFixed(State::Minimized, false),
            _ => return None,
        })
    }

    fn document_value(value_type: &str) -> Option<Self> {
        let obsolete_items = match value_type {
            "AttributesChanged" => option_flags::OBSOLETE_ATTRIBUTES,
            "ContentChanged" => option_flags::OBSOLETE_CHILDREN,
            "Reload" => {
                option_flags::OBSOLETE_CHILDREN
                    | option_flags::OBSOLETE_NAME
                    | option_flags::OBSOLETE_DESCRIPTION
                    | option_flags::OBSOLETE_ATTRIBUTES
                    | option_flags::OBSOLETE_RELATIONS
            }
            "LoadStopped" | "LoadComplete" => {
                return Some(Self::StateFixed(State::Busy, false));
            }
            _ => return None,
        };
        Some(Self::Invalidate(obsolete_items))
    }
}

/// Says whether the detail of a `children-changed` announces an addition or a removal.
pub(super) fn is_addition(detail: &str) -> Option<bool> {
    match detail {
        "add" => Some(true),
        "remove" => Some(false),
        _ => None,
    }
}
