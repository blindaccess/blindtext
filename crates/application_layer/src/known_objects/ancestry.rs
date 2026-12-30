//! What is around an object, also when the wrappers that only lay it out are skipped.

use accessible_mirror::{
    Mirror, ViewObject, interfaces::Interface, navigation_target::HEIGHT_MAXIMUM, option_flags,
};
use domain::{ObjectId, Role, collapsible_review_container};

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
        && !view.interfaces.has(Interface::Action)
        && !view.interfaces.has(Interface::Text)
        && collapsible_review_container(&view.as_domain())
}

/// Goes up to the first parent that keeps its own position.
#[must_use]
pub fn unwrapped_parent(mirror: &Mirror, current: ViewObject<'_>) -> Option<ObjectId> {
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

/// Preserves the container's neighbors that were skipped on entry.
#[must_use]
pub fn sibling_anchor<'a>(mirror: &'a Mirror, mut current: ViewObject<'a>) -> ViewObject<'a> {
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

/// Follows the single link only if its destination is confirmed by the mirror.
#[must_use]
pub fn simplify<'a>(mirror: &'a Mirror, mut current: ViewObject<'a>) -> ViewObject<'a> {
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

/// The first child, if the mirror knows it.
#[must_use]
pub fn first_child(mirror: &Mirror, parent: ViewObject<'_>) -> Option<ObjectId> {
    let mut candidates = mirror.objects_of(parent.application_layer).filter(|view| {
        let object = view.as_domain();
        object.parent_node == Some(parent.id) && object.index_in_parent == Some(0)
    });
    let item = candidates.next()?;
    (candidates.next().is_none() && safe_view(&item)).then_some(item.id)
}

/// Tells whether an object is among the known ancestors of another one.
#[must_use]
pub fn ancestor_check(mirror: &Mirror, ancestor: ObjectId, mut child: ObjectId) -> bool {
    for _ in 0..HEIGHT_MAXIMUM {
        let Some(parent_node) = mirror
            .accessible_object(child)
            .filter(|view| !view.obsolete(option_flags::OBSOLETE_PARENT))
            .and_then(|view| view.parent_node)
        else {
            return false;
        };
        if parent_node == ancestor {
            return true;
        }
        child = parent_node;
    }
    false
}

/// Tells whether an object still has its card and its role.
#[must_use]
pub fn safe_view(view: &ViewObject<'_>) -> bool {
    !view.defunct() && view.as_domain().role != Role::Invalid
}
