//! Where each object is in a page, and the lists of those with one role.

use std::cmp::Ordering;

use domain::{NavigationDirection, ObjectId, Role, StructuralElement, object_current};

use crate::item_set::Mirror;
use crate::navigation_target::{PAGE_HEIGHT, find_document, web_document};
use crate::view::ViewObject;
use crate::{INDEXED_ROLES, option_flags};

/// Elements that one list can hold. A list of this size may have been cut.
pub const RESULT_LIMIT: usize = 512;

/// Room for the steps from a page to any of its objects, as deep as the page itself is looked for.
pub type PageSteps = [(u32, u32); PAGE_HEIGHT];
/// That room, still empty.
pub const NO_STEPS: PageSteps = [(0, 0); PAGE_HEIGHT];

/// Scope of the search in a known document.
#[derive(Clone, Copy)]
pub enum CollectionOrigin {
    Root,
    Relative {
        object: ObjectId,
        direction: NavigationDirection,
    },
}

/// The roles of an element. The applications and the local index are asked with the same ones.
#[must_use]
pub const fn structural_roles(element: StructuralElement) -> Option<&'static [Role]> {
    let Some(category) = category_index(element) else {
        return None;
    };
    Some(INDEXED_ROLES[category])
}

/// Compares where two objects are in a document. One without a known place goes last.
#[must_use]
pub fn compare_places(
    mirror: &Mirror,
    document: ObjectId,
    (first, second): (Option<ObjectId>, Option<ObjectId>),
) -> Ordering {
    let (mut one, mut two) = (NO_STEPS, NO_STEPS);
    let first = first.and_then(|id| page_order_in(mirror, id, document, &mut one));
    let second = second.and_then(|id| page_order_in(mirror, id, document, &mut two));
    match (first, second) {
        (Some(first), Some(second)) => first.cmp(second),
        _ => second.is_some().cmp(&first.is_some()),
    }
}

/// The list of roles that has this element.
#[must_use]
pub const fn category_index(element: StructuralElement) -> Option<usize> {
    Some(match element {
        StructuralElement::Title => 0,
        StructuralElement::Link => 1,
        StructuralElement::FieldOfForm => 2,
        StructuralElement::Grid => 3,
        _ => return None,
    })
}

/// Whether an object is in the page, without looking at where.
#[must_use]
pub fn is_inside(mirror: &Mirror, id: ObjectId, root: ObjectId) -> bool {
    find_document(mirror, id, |view| view.id == root).is_some()
}

/// The steps from the root to an object, without the places that are no longer known.
#[must_use]
pub fn page_order(mirror: &Mirror, id: ObjectId, root: ObjectId) -> Option<Vec<(u32, u32)>> {
    let mut steps = NO_STEPS;
    Some(page_order_in(mirror, id, root, &mut steps)?.to_vec())
}

/// The same, in a buffer of whoever asks.
pub fn page_order_in<'a>(
    mirror: &Mirror,
    id: ObjectId,
    root: ObjectId,
    steps: &'a mut PageSteps,
) -> Option<&'a [(u32, u32)]> {
    let mut current = id;
    for cursor in (0..=steps.len()).rev() {
        if current == root {
            return Some(&steps[cursor..]);
        }
        let place = cursor.checked_sub(1)?;
        let view = mirror.accessible_object(current)?;
        if view.role.is_private() || view.defunct() || view.obsolete(option_flags::OBSOLETE_ROLE) {
            return None;
        }
        let index = view
            .index_in_parent
            .filter(|_| !view.obsolete(option_flags::OBSOLETE_INDEX));
        steps[place] = (index.unwrap_or(u32::MAX), current.number());
        current = view
            .parent_node
            .filter(|_| !view.obsolete(option_flags::OBSOLETE_PARENT))?;
    }
    None
}

/// Whether an object has one of these roles now, and the user can go to it.
#[must_use]
pub fn matches_role(view: &ViewObject<'_>, roles: &[Role]) -> bool {
    !view.obsolete(option_flags::OBSOLETE_ROLE | option_flags::OBSOLETE_STATES)
        && object_current(view.states)
        && view.role != Role::FieldOfPassword
        && roles.contains(&view.role)
}

/// The objects with these roles that the copy already has, in the order of the page.
#[must_use]
pub fn known_collection(
    mirror: &Mirror,
    document: ObjectId,
    roles: &[Role],
    origin: CollectionOrigin,
) -> Vec<ObjectId> {
    let Some(root) = mirror.accessible_object(document) else {
        return Vec::new();
    };
    let containing_document = web_document(mirror, document);
    let matches = mirror
        .objects_of(root.application_layer)
        .filter(|view| matches_role(view, roles))
        .filter(|view| {
            containing_document.is_some() && web_document(mirror, view.id) == containing_document
        })
        .filter_map(|view| page_order(mirror, view.id, document).map(|order| (order, view.id)));
    match origin {
        CollectionOrigin::Root => {
            let mut ordered: Vec<_> = matches.collect();
            ordered.sort_unstable();
            ordered
                .into_iter()
                .take(RESULT_LIMIT)
                .map(|(_, id)| id)
                .collect()
        }
        CollectionOrigin::Relative { object, direction } => {
            let Some(anchor) = page_order(mirror, object, document) else {
                return Vec::new();
            };
            let nearest = match direction {
                NavigationDirection::Next => matches.filter(|(order, _)| *order > anchor).min(),
                NavigationDirection::Previous => matches.filter(|(order, _)| *order < anchor).max(),
            };
            nearest.into_iter().map(|(_, id)| id).collect()
        }
    }
}
