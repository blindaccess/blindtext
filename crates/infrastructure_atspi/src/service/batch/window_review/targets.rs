use std::collections::HashMap;

use accessible_mirror::{
    Mirror, ViewObject,
    navigation_target::{Privacy, enclosing_window, privacy_of, web_document},
    option_flags,
    page_order::{NO_STEPS, is_inside, page_order, page_order_in},
};
use domain::{AccessibleEvent, Happening, ObjectId, ObjectProperty, Role, State, object_current};

use super::{DocumentExtent, RequestWindowReview, ReviewScope, WindowReviewSource};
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

// Tell whether all that is around an object is known and is not private.
fn is_public_inside(mirror: &Mirror, id: ObjectId, root: ObjectId) -> bool {
    page_order_in(mirror, id, root, &mut NO_STEPS.clone()).is_some()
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
        .filter(|view| is_inside(mirror, view.id, root))
        .filter_map(|view| page_order(mirror, view.id, root).map(|order| (order, view.id)))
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
        .any(|view| is_inside(mirror, view.id, root))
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

// Reuses the ranges by identifier and prepares those of each addition.
fn retain_source(previous: &mut Vec<WindowReviewSource>, id: ObjectId) -> WindowReviewSource {
    if let Some(index) = previous.iter().position(|source| source.id == id) {
        return previous.swap_remove(index);
    }
    WindowReviewSource { id, content: None }
}

// Identifies events that change the selection of visible objects.
pub(super) fn changes_review_targets(event: &AccessibleEvent<'_>) -> bool {
    match event.what {
        Happening::Child(..)
        | Happening::Property(ObjectProperty::Role | ObjectProperty::Parent, _) => true,
        Happening::State { state, .. } => {
            matches!(
                state,
                State::Obsolete | State::Stale | State::VisibleInScreen | State::Visible
            )
        }
        _ => false,
    }
}

// Finds the changes whose text has to be cut again.
pub(super) fn changes_review_content(event: &AccessibleEvent<'_>) -> bool {
    matches!(
        event.what,
        Happening::View | Happening::Text { .. } | Happening::Property(ObjectProperty::Name, _)
    )
}

#[cfg(test)]
mod test_suite {
    use crate::mirror_feed::MirrorFeed;
    use accessible_mirror::{
        LimitsMirror,
        interfaces::{Interface, Interfaces},
    };
    use domain::StateSet;
    use infrastructure_dbus::MessageText;

    use super::*;
    use crate::atspi_event::decode_event;
    use crate::tests_common::event_bytes;

    // The clear text that hangs from a password is not part of its window.
    #[test]
    fn a_text_inside_a_password_is_not_reviewed() {
        let mut mirror = Mirror::new(LimitsMirror::default()).unwrap();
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
            object.role(role.number());
            object.states(StateSet::default());
            object.interfaces(Interfaces::default());
        }
        let object = |path| mirror.id_of(":1.1", path).unwrap();
        let window = object("/window");
        assert!(is_public_inside(&mirror, object("/public/text"), window));
        assert!(!is_public_inside(&mirror, object("/secret/text"), window));
        let (public, secret) = (object("/public/text"), object("/secret/text"));
        assert_eq!(privacy_of(&mirror, public), Privacy::Public);
        assert_eq!(privacy_of(&mirror, secret), Privacy::Private);
        // what is around the focus may be a password once its role has changed
        for path in ["/public", "/secret"] {
            let detail = "accessible-role";
            let bytes = event_bytes(
                ["Object", "PropertyChange"],
                [":1.1", path],
                detail,
                0,
                None,
            );
            let message = MessageText::decode_message(&bytes).unwrap();
            mirror.apply_event(&decode_event(&message).unwrap());
        }
        assert_eq!(privacy_of(&mirror, public), Privacy::InDoubt);
        assert_eq!(privacy_of(&mirror, secret), Privacy::Private);
    }

    // Preformatted text is a section, and a loose text hangs from the document.
    #[test]
    fn a_static_text_is_read_once_under_any_parent() {
        let mut mirror = Mirror::new(LimitsMirror::default()).unwrap();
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
                interfaces.add(Interface::Text);
                let mut states = StateSet::default();
                states.insert_item(State::VisibleInScreen);
                object.index_card("uno dos", "", 0, above.or(Some((":1.1", "/null"))));
                object.role(role.number());
                object.states(states);
                object.interfaces(interfaces);
            }
            let text = mirror.id_of(":1.1", "/text").unwrap();
            let view = mirror.accessible_object(text).unwrap();
            assert_eq!(repeats_parent_text(&mirror, &view, true), repeated);
        }
    }
}
