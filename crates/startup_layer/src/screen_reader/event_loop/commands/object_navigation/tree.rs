//! Skips layout wrappers without losing the meaningful objects.

use domain::{ObjectId, collapsible_review_container};
use infrastructure_atspi::generated::constants::{
    INTERFACE_ORG_A11Y_ATSPI_ACTION, INTERFACE_ORG_A11Y_ATSPI_TEXT,
};
use infrastructure_atspi::mirror::{Mirror, ViewObject, table::option_flags};
use infrastructure_atspi::navigation_target::HEIGHT_MAXIMUM;

use super::first_child;

// Containers with actions or their own text keep their position.
fn transparent(view: ViewObject<'_>) -> bool {
    const REQUIRED: u16 = option_flags::OBSOLETE_ROLE
        | option_flags::OBSOLETE_NAME
        | option_flags::OBSOLETE_DESCRIPTION
        | option_flags::OBSOLETE_STATES
        | option_flags::OBSOLETE_INTERFACES
        | option_flags::OBSOLETE_CHILDREN;
    !view.defunct()
        && !view.obsolete(REQUIRED)
        && !view.interfaces.has(INTERFACE_ORG_A11Y_ATSPI_ACTION)
        && !view.interfaces.has(INTERFACE_ORG_A11Y_ATSPI_TEXT)
        && collapsible_review_container(&view.as_domain())
}

// Goes up to the first parent that keeps its own position.
pub(super) fn parent(mirror: &Mirror, current: ViewObject<'_>) -> Option<ObjectId> {
    let mut parent = current.as_domain().parent_node?;
    for _ in 0..HEIGHT_MAXIMUM {
        let Some(view) = mirror
            .accessible_object(parent)
            .filter(|view| transparent(*view))
        else {
            return Some(parent);
        };
        parent = view.as_domain().parent_node?;
    }
    None
}

// Preserves the container's neighbors that were skipped on entry.
pub(super) fn sibling_anchor<'a>(
    mirror: &'a Mirror,
    mut current: ViewObject<'a>,
) -> ViewObject<'a> {
    for _ in 0..HEIGHT_MAXIMUM {
        let Some(parent) = current
            .as_domain()
            .parent_node
            .and_then(|id| mirror.accessible_object(id))
            .filter(|view| transparent(*view))
        else {
            break;
        };
        current = parent;
    }
    current
}

// Follows the single link only if its destination is confirmed by the mirror.
pub(super) fn simplify<'a>(mirror: &'a Mirror, mut current: ViewObject<'a>) -> ViewObject<'a> {
    for _ in 0..HEIGHT_MAXIMUM {
        if !transparent(current) {
            break;
        }
        let Some(child) = first_child(mirror, current).and_then(|id| mirror.accessible_object(id))
        else {
            break;
        };
        current = child;
    }
    current
}
