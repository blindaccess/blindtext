use std::collections::HashMap;

use domain::{ObjectId, Role, object_current};

use super::{DocumentExtent, RequestWindowReview, ReviewScope, WindowReviewSource};
use crate::input_event::AtspiEvent;
use crate::mirror::{Mirror, ViewObject, table::option_flags};
use crate::navigation_target::{
    HEIGHT_MAXIMUM, Privacy, enclosing_window, find_document, privacy_of, web_document,
};
use crate::review_content::{reviewable_document_text, reviewable_text};

pub(super) const MAXIMUM_REVIEW_SOURCES: usize = 64;

// Finds the root that corresponds to the requested revision.
pub(super) fn review_root(mirror: &Mirror, id: ObjectId, scope: ReviewScope) -> Option<ObjectId> {
    match scope {
        ReviewScope::Window => enclosing_window(mirror, id),
        ReviewScope::Document => web_document(mirror, id),
    }
}

// Replaces the local selection and keeps the text of the objects that remain in view.
pub(super) fn refresh_review_targets(mirror: &Mirror, request: &mut RequestWindowReview) {
    if !std::mem::take(&mut request.targets_changed) {
        return;
    }
    let Some(anchor) = mirror.accessible_object(request.anchor) else {
        request.sources.clear();
        return;
    };
    match request.scope {
        ReviewScope::Window => refresh_window_targets(mirror, request, anchor),
        ReviewScope::Document => refresh_document_targets(mirror, request, anchor),
    }
}

// Keeps focus as the first source of the window revision.
fn refresh_window_targets(
    mirror: &Mirror,
    request: &mut RequestWindowReview,
    anchor: ViewObject<'_>,
) {
    let mut previous = std::mem::take(&mut request.sources);
    if privacy_of(mirror, anchor.id) == Privacy::Public {
        request
            .sources
            .push(retain_source(&mut previous, anchor.id));
    }
    request.partial = false;
    if request.root == anchor.id {
        return;
    }
    for view in mirror
        .objects_of(anchor.application_layer)
        .filter(reviewable_text)
    {
        if view.id == anchor.id
            || enclosing_window(mirror, view.id) != Some(request.root)
            || !is_public_inside(mirror, view.id, request.root)
        {
            continue;
        }
        if request.sources.len() == MAXIMUM_REVIEW_SOURCES {
            request.partial = true;
            break;
        }
        request.sources.push(retain_source(&mut previous, view.id));
    }
}

// Tell whether all that is around an object is known and is not a password.
fn is_public_inside(mirror: &Mirror, id: ObjectId, root: ObjectId) -> bool {
    document_order_in(mirror, id, root, &mut [(0, 0); HEIGHT_MAXIMUM]).is_some()
}

// Sorts the known text of the document by its position in the tree.
fn refresh_document_targets(
    mirror: &Mirror,
    request: &mut RequestWindowReview,
    anchor: ViewObject<'_>,
) {
    let root = request.root;
    let expanded = matches!(request.extent, DocumentExtent::Expanded { .. });
    let limit = request.extent.source_limit();
    let mut candidates: Vec<_> = mirror
        .objects_of(anchor.application_layer)
        .filter(|view| reviewable_document_text(view, expanded))
        .filter(|view| object_current(view.states))
        .filter(|view| !repeats_parent_text(mirror, view, expanded))
        .filter(|view| view.role != Role::DocumentWeb)
        .filter(|view| inside_review_document(mirror, view.id, root))
        .filter_map(|view| document_order(mirror, view.id, root).map(|order| (order, view.id)))
        .filter(|(order, _)| request.extent.includes(order))
        .take(limit + 1)
        .collect();
    request.partial =
        candidates.len() > limit || !expanded && has_text_out_of_view(mirror, anchor, root);
    candidates.truncate(limit);
    candidates.sort_unstable();
    // Index existing ranges once for large document refreshes.
    let mut previous_ranges: HashMap<_, _> = request
        .sources
        .drain(..)
        .filter_map(|source| Some((source.id, source.content?)))
        .collect();
    request
        .sources
        .extend(candidates.into_iter().map(|(_, id)| WindowReviewSource {
            id,
            content: previous_ranges.remove(&id),
        }));
    if request.sources.is_empty()
        && mirror
            .accessible_object(root)
            .is_some_and(|view| reviewable_document_text(&view, expanded))
    {
        request.sources.push(WindowReviewSource {
            id: root,
            content: previous_ranges.remove(&root),
        });
    }
}

// Tell whether the page has text that is only missing here because the window does not show it.
fn has_text_out_of_view(mirror: &Mirror, anchor: ViewObject<'_>, root: ObjectId) -> bool {
    mirror
        .objects_of(anchor.application_layer)
        .filter(|view| {
            reviewable_document_text(view, true) && !reviewable_document_text(view, false)
        })
        .filter(|view| object_current(view.states) && view.role != Role::DocumentWeb)
        .any(|view| inside_review_document(mirror, view.id, root))
}

// Check membership without allocating a path for unrelated browser objects.
pub(super) fn inside_review_document(mirror: &Mirror, id: ObjectId, root: ObjectId) -> bool {
    find_document(mirror, id, |view| view.id == root).is_some()
}

// Skip a static child, because the text of its parent already has it whatever the parent is. The
// document itself does not count: its own text is not reviewed.
pub(super) fn repeats_parent_text(mirror: &Mirror, view: &ViewObject<'_>, expanded: bool) -> bool {
    view.role == Role::TextStatic
        && !view.obsolete(option_flags::OBSOLETE_PARENT)
        && view
            .parent_node
            .and_then(|parent| mirror.accessible_object(parent))
            .is_some_and(|parent| {
                parent.role != Role::DocumentWeb
                    && reviewable_document_text(&parent, expanded)
                    && object_current(parent.states)
            })
}

// Composes the ordinal path from the root, without using expired indexes.
pub(in super::super) fn document_order(
    mirror: &Mirror,
    id: ObjectId,
    root: ObjectId,
) -> Option<Vec<(u32, u32)>> {
    let mut steps = [(0, 0); HEIGHT_MAXIMUM];
    Some(document_order_in(mirror, id, root, &mut steps)?.to_vec())
}

// Write ordinal steps into a stack buffer for indexed jumps.
pub(in super::super) fn document_order_in<'a>(
    mirror: &Mirror,
    id: ObjectId,
    root: ObjectId,
    steps: &'a mut [(u32, u32); HEIGHT_MAXIMUM],
) -> Option<&'a [(u32, u32)]> {
    let mut current = id;
    for cursor in (1..=HEIGHT_MAXIMUM).rev() {
        if current == root {
            return Some(&steps[cursor..]);
        }
        let view = mirror.accessible_object(current)?;
        if view.role == Role::FieldOfPassword
            || view.defunct()
            || view.obsolete(option_flags::OBSOLETE_ROLE)
        {
            return None;
        }
        let index = view
            .index_in_parent
            .filter(|_| !view.obsolete(option_flags::OBSOLETE_INDEX));
        steps[cursor - 1] = (index.unwrap_or(u32::MAX), current.input_value());
        current = view
            .parent_node
            .filter(|_| !view.obsolete(option_flags::OBSOLETE_PARENT))?;
    }
    None
}

// Reuses the ranges by identifier and prepares those of each addition.
fn retain_source(previous: &mut Vec<WindowReviewSource>, id: ObjectId) -> WindowReviewSource {
    if let Some(index) = previous.iter().position(|source| source.id == id) {
        return previous.swap_remove(index);
    }
    WindowReviewSource { id, content: None }
}

// Identifies events that change the selection of visible objects.
pub(super) fn changes_review_targets(event: &AtspiEvent<'_>) -> bool {
    matches!(
        (event.class_kind, event.value_type, event.detail),
        ("Object", "ChildrenChanged", _)
            | ("Object", "StateChanged", "defunct" | "showing" | "visible")
            | (
                "Object",
                "PropertyChange",
                "accessible-role" | "accessible-parent"
            )
    )
}

// Identifica cambios cuyo texto debe volver a recortarse.
pub(super) fn changes_review_content(event: &AtspiEvent<'_>) -> bool {
    matches!(
        (event.class_kind, event.value_type),
        (
            "Object",
            "BoundsChanged" | "TextBoundsChanged" | "VisibleDataChanged" | "TextChanged"
        )
    ) || (event.class_kind, event.value_type, event.detail)
        == ("Object", "PropertyChange", "accessible-name")
        || event.changes_terminal_view()
}

#[cfg(test)]
mod test_suite {
    use domain::{State, StateSet};
    use infrastructure_dbus::MessageText;

    use super::*;
    use crate::generated::constants::INTERFACE_ORG_A11Y_ATSPI_TEXT;
    use crate::input_event::decode_event;
    use crate::mirror::{LimitsMirror, interfaces::Interfaces};
    use crate::tests_common::input_event;

    // The clear text that hangs from a password is not part of its window.
    #[test]
    fn a_text_inside_a_password_is_not_reviewed() {
        let mut mirror = Mirror::new_item(LimitsMirror::default()).unwrap();
        mirror.register_application(":1.1").unwrap();
        for (path, role, parent) in [
            ("/window", Role::Pane, "/root"),
            ("/public", Role::Panel, "/window"),
            ("/secret", Role::FieldOfPassword, "/window"),
            ("/public/text", Role::TextStatic, "/public"),
            ("/secret/text", Role::TextStatic, "/secret"),
        ] {
            let mut object = mirror.edit(":1.1", path).unwrap();
            object.index_card("", "", 0, Some((":1.1", parent)));
            object.role(role.input_value());
            object.states(StateSet::default());
            object.interfaces(Interfaces::default());
        }
        let object = |path| mirror.id_de(":1.1", path).unwrap();
        let window = object("/window");
        assert!(is_public_inside(&mirror, object("/public/text"), window));
        assert!(!is_public_inside(&mirror, object("/secret/text"), window));
        let (public, secret) = (object("/public/text"), object("/secret/text"));
        assert_eq!(privacy_of(&mirror, public), Privacy::Public);
        assert_eq!(privacy_of(&mirror, secret), Privacy::Private);
        // what is around the focus may be a password once its role has changed
        for path in ["/public", "/secret"] {
            let detail = "accessible-role";
            let bytes = input_event("Object", ":1.1", path, "PropertyChange", detail, 0, None);
            let message = MessageText::decode_message(&bytes).unwrap();
            mirror.apply_event(&decode_event(&message).unwrap());
        }
        assert_eq!(privacy_of(&mirror, public), Privacy::InDoubt);
        assert_eq!(privacy_of(&mirror, secret), Privacy::Private);
    }

    // Preformatted text is a section, and a loose text hangs from the document.
    #[test]
    fn a_static_text_is_read_once_under_any_parent() {
        let mut mirror = Mirror::new_item(LimitsMirror::default()).unwrap();
        mirror.register_application(":1.1").unwrap();
        for (parent, repeated) in [
            (Role::Section, true),
            (Role::Paragraph, true),
            (Role::Panel, true),
            (Role::DocumentWeb, false),
        ] {
            for (path, role, above) in [
                ("/parent", parent, None),
                ("/text", Role::TextStatic, Some((":1.1", "/parent"))),
            ] {
                let mut object = mirror.edit(":1.1", path).unwrap();
                let mut interfaces = Interfaces::default();
                interfaces.add_to_end(INTERFACE_ORG_A11Y_ATSPI_TEXT);
                let mut states = StateSet::default();
                states.insert_item(State::VisibleInScreen);
                object.index_card("uno dos", "", 0, above.or(Some((":1.1", "/null"))));
                object.role(role.input_value());
                object.states(states);
                object.interfaces(interfaces);
            }
            let text = mirror.id_de(":1.1", "/text").unwrap();
            let view = mirror.accessible_object(text).unwrap();
            assert_eq!(repeats_parent_text(&mirror, &view, true), repeated);
        }
    }
}
