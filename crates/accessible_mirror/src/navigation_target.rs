//! Search for the object with focus in the mirror and its chain of ancestors.
//!
//! Only reads the mirror: it queries nothing on the bus. It serves the `navigation_target` diagnostic.

use domain::{ObjectId, Role, State, WebPlace, is_role_window, object_current};

use crate::{Mirror, ViewObject, option_flags};

/// Maximum height of the walk up through parents, the same one the focus batch uses.
pub const HEIGHT_MAXIMUM: usize = 48;

/// The most steps from an object to its page. Many pages nest more containers than the ones that are
/// asked for a focus, and the limit only ends a chain that goes round.
pub(crate) const PAGE_HEIGHT: usize = 512;

// Finds the nearest current web document to the object.
#[must_use]
pub fn web_document(mirror: &Mirror, object: ObjectId) -> Option<ObjectId> {
    find_document(mirror, object, |view| {
        view.role == Role::DocumentWeb && object_current(view.states)
    })
}

/// Tells apart an object that is in no page from one whose page nobody can tell yet.
#[must_use]
pub fn web_place(mirror: &Mirror, object: ObjectId) -> WebPlace {
    if let Some(document) = web_document(mirror, object) {
        return WebPlace::Inside(document);
    }
    let doubtful = option_flags::OBSOLETE_ROLE | option_flags::OBSOLETE_PARENT;
    let mut current = object;
    for _ in 0..PAGE_HEIGHT {
        let Some(view) = mirror.accessible_object(current) else {
            return WebPlace::Unknown;
        };
        // A page that is not current may be one that has not finished loading.
        if view.defunct() || view.obsolete(doubtful) || view.role == Role::DocumentWeb {
            return WebPlace::Unknown;
        }
        match view.parent_node.filter(|parent| *parent != current) {
            Some(parent) => current = parent,
            None => return WebPlace::Outside,
        }
    }
    WebPlace::Unknown
}

/// Whether the text of an object can be read, as far as the objects around it are known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Privacy {
    Public,
    /// One of them has another role now, and nobody has asked which.
    InDoubt,
    /// One of them is a password, or nobody knows what it is.
    Private,
}

/// Looks for a private role from an object upwards, as far as its page may be.
#[must_use]
pub fn privacy_of(mirror: &Mirror, id: ObjectId) -> Privacy {
    let mut privacy = Privacy::Public;
    let mut next = Some(id);
    for _ in 0..PAGE_HEIGHT {
        let Some(view) = next.and_then(|id| mirror.accessible_object(id)) else {
            return privacy;
        };
        let is_old = view.obsolete(option_flags::OBSOLETE_ROLE);
        if view.role == Role::FieldOfPassword || !is_old && view.role.is_private() {
            return Privacy::Private;
        }
        if is_old {
            privacy = Privacy::InDoubt;
        }
        next = view.parent_node.filter(|parent| *parent != view.id);
    }
    // somebody holds the last one, and nobody has looked at it
    Privacy::InDoubt
}

/// Tells whether an object is a password field or is inside one. What was one and may be something else
/// now still counts, and an object around it that nobody knows does not.
#[must_use]
pub fn in_password(mirror: &Mirror, id: ObjectId) -> bool {
    let mut next = Some(id);
    for _ in 0..PAGE_HEIGHT {
        let Some(view) = next.and_then(|id| mirror.accessible_object(id)) else {
            break;
        };
        if view.role == Role::FieldOfPassword {
            return true;
        }
        next = view.parent_node.filter(|parent| *parent != view.id);
    }
    false
}

/// Where the document that ended its load is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum LoadPlace {
    /// It is inside another document of the web.
    Frame,
    /// Its card came, but not the ones of everything around it.
    InDoubt,
    /// Nobody has its card yet.
    Unknown,
    /// Nothing around it is a document of the web.
    Page,
}

/// Looks for a document of the web around another one, and not at itself.
#[must_use]
pub fn load_place(mirror: &Mirror, document: ObjectId) -> LoadPlace {
    let Some(mut view) = mirror.accessible_object(document) else {
        return LoadPlace::Unknown;
    };
    if view.role != Role::DocumentWeb {
        return LoadPlace::InDoubt;
    }
    for _ in 0..PAGE_HEIGHT {
        if view.defunct() || view.obsolete(option_flags::OBSOLETE_PARENT) {
            return LoadPlace::InDoubt;
        }
        let Some(parent) = view.parent_node.filter(|parent| *parent != view.id) else {
            return LoadPlace::Page;
        };
        let Some(around) = mirror.accessible_object(parent) else {
            return LoadPlace::InDoubt;
        };
        if around.role == Role::DocumentWeb && !around.obsolete(option_flags::OBSOLETE_ROLE) {
            return LoadPlace::Frame;
        }
        view = around;
    }
    LoadPlace::InDoubt
}

// Find the nearest live modal ancestor inside the requested web document.
#[must_use]
pub fn web_modal(mirror: &Mirror, focus: ObjectId, document: ObjectId) -> Option<ObjectId> {
    let mut current = focus;
    // as far as the page is looked for, or a dialog between both would be missed
    for _ in 0..PAGE_HEIGHT {
        if current == document {
            return None;
        }
        let view = mirror.accessible_object(current)?;
        if matches!(view.role, Role::Dialog | Role::Alert)
            && !view.obsolete(option_flags::OBSOLETE_ROLE | option_flags::OBSOLETE_STATES)
            && object_current(view.states)
            && view.states.includes(State::Modal)
        {
            return (web_document(mirror, current) == Some(document)).then_some(current);
        }
        current = view
            .as_domain()
            .parent_node
            .filter(|parent| *parent != current)?;
    }
    None
}

// Find the nearest window or dialog, only through parents that are known.
#[must_use]
pub fn enclosing_window(mirror: &Mirror, object: ObjectId) -> Option<ObjectId> {
    let mut current = object;
    for _ in 0..HEIGHT_MAXIMUM {
        let view = mirror.accessible_object(current)?;
        if view.defunct() || view.obsolete(option_flags::OBSOLETE_ROLE) {
            return None;
        }
        if is_role_window(view.role) || view.role == Role::Dialog {
            return Some(current);
        }
        if view.obsolete(option_flags::OBSOLETE_PARENT) {
            return None;
        }
        current = view.parent_node.filter(|parent| *parent != current)?;
    }
    None
}

// Find the window of the desktop that has an object, above any dialog of a page.
#[must_use]
pub fn desktop_window(mirror: &Mirror, object: ObjectId) -> Option<ObjectId> {
    let mut current = object;
    for _ in 0..HEIGHT_MAXIMUM {
        let view = mirror.accessible_object(current)?;
        if view.obsolete(option_flags::OBSOLETE_PARENT) {
            return None;
        }
        let parent = view.parent_node.filter(|parent| *parent != current)?;
        if mirror.accessible_object(parent)?.role == Role::ApplicationInstance {
            return Some(current);
        }
        current = parent;
    }
    None
}

// Search the full mirror depth even when speech lists fewer ancestors.
#[must_use]
pub fn find_document(
    mirror: &Mirror,
    object: ObjectId,
    accepts: impl Fn(ViewObject<'_>) -> bool,
) -> Option<ObjectId> {
    let mut current = object;
    for _ in 0..PAGE_HEIGHT {
        let view = mirror.accessible_object(current)?;
        if !view.defunct() && !view.obsolete(option_flags::OBSOLETE_ROLE) && accepts(view) {
            return Some(current);
        }
        current = view
            .as_domain()
            .parent_node
            .filter(|parent| *parent != current)?;
    }
    None
}

/// The object chosen as focus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObjectFocused {
    pub id: ObjectId,
    /// Some ancestor, or the object itself, has the `active_state` state: it is in the active window.
    pub window_active: bool,
    /// Objects with the `focused` state across the whole mirror. In a healthy session there is
    /// usually one per application with an open window, even though only one window is active.
    pub candidates: usize,
}

/// The ancestors of an object, from the parent upward. The walk ends when the mirror no longer
/// knows the parent, when a parent repeats, or on reaching [`HEIGHT_MAXIMUM`].
#[must_use]
pub fn ancestor_nodes(mirror: &Mirror, id: ObjectId) -> Vec<ObjectId> {
    let mut string: Vec<ObjectId> = Vec::new();
    let mut object = id;
    while string.len() < HEIGHT_MAXIMUM {
        let Some(parent_node) = mirror
            .accessible_object(object)
            .and_then(|view| view.parent_node)
        else {
            break;
        };
        // An object that points to itself, or a cycle, must not leave the walk in a loop.
        if parent_node == id
            || string.contains(&parent_node)
            || mirror.accessible_object(parent_node).is_none()
        {
            break;
        }
        string.push(parent_node);
        object = parent_node;
    }
    string
}

/// Fills `destination` with the ancestors of `id` from the root down to the parent, and returns how
/// many it wrote. Does not reserve memory. The walk ends the same way as in [`ancestor_nodes`].
///
/// If the chain does not fit in `destination`, it keeps the ones higher up: the window and its
/// application are the ones that identify the context, and the containers below repeat focus to
/// focus.
#[must_use]
pub fn ancestors_in(mirror: &Mirror, id: ObjectId, destination: &mut [ObjectId]) -> usize {
    let mut visited_items: [Option<ObjectId>; HEIGHT_MAXIMUM] = [None; HEIGHT_MAXIMUM];
    let mut length = 0;
    let mut object = id;
    while length < HEIGHT_MAXIMUM {
        let Some(parent_node) = mirror
            .accessible_object(object)
            .and_then(|view| view.parent_node)
        else {
            break;
        };
        if parent_node == id
            || visited_items[..length].contains(&Some(parent_node))
            || mirror.accessible_object(parent_node).is_none()
        {
            break;
        }
        visited_items[length] = Some(parent_node);
        length += 1;
        object = parent_node;
    }
    let preserve_state = length.min(destination.len());
    let jump = length - preserve_state;
    let mut written = 0;
    for (item_index, parent_node) in visited_items[..length].iter().enumerate() {
        let Some(parent_node) = *parent_node else {
            continue;
        };
        if item_index < jump {
            continue;
        }
        destination[written] = parent_node;
        written += 1;
    }
    destination[..written].reverse();
    written
}

/// The nearest object above this one that is a window, however deep the object is.
#[must_use]
pub fn nearest_window(mirror: &Mirror, id: ObjectId) -> Option<ViewObject<'_>> {
    let mut current = mirror.accessible_object(id)?;
    for _ in 0..HEIGHT_MAXIMUM {
        let parent = current.parent_node.filter(|parent| *parent != current.id)?;
        current = mirror.accessible_object(parent)?;
        if is_role_window(current.role) {
            return Some(current);
        }
    }
    None
}

fn with_state_active(mirror: &Mirror, id: ObjectId) -> bool {
    mirror
        .accessible_object(id)
        .is_some_and(|view| view.states.includes(State::ActiveState))
}

/// Chooses the object with focus: among those with the `focused` state that are not destroyed, the
/// first whose window is active; if none has one, the first. `None` if there is none.
#[must_use]
pub fn search_focused(mirror: &Mirror) -> Option<ObjectFocused> {
    let mut candidates = 0;
    let mut chosen: Option<(ObjectId, bool)> = None;
    for (application_layer, _) in mirror.applications() {
        for view in mirror.objects_of(application_layer) {
            if !view.states.includes(State::Focused) || view.defunct() {
                continue;
            }
            candidates += 1;
            let active = with_state_active(mirror, view.id)
                || ancestor_nodes(mirror, view.id)
                    .into_iter()
                    .any(|ancestor| with_state_active(mirror, ancestor));
            // The first one that matches wins; one in an active window displaces one that is not.
            if chosen.is_none_or(|(_, already_active)| active && !already_active) {
                chosen = Some((view.id, active));
            }
        }
    }
    chosen.map(|(id, window_active)| ObjectFocused {
        id,
        window_active,
        candidates,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use domain::StateSet;

    use super::*;
    use crate::interfaces::Interfaces;
    use crate::test_objects::mirror_with;

    const SENDER: &str = ":1.7";

    // However deep the focus is, its dialog limits what is listed, and without one the page does.
    #[test]
    fn a_modal_dialog_is_found_as_far_as_the_page() {
        for levels in [46, 47, 48, 90] {
            for is_modal in [true, false] {
                let mut mirror = mirror_with(SENDER, "/page", "", Role::DocumentWeb);
                let mut add = |path: &str, parent: &str, role: Role, modal: bool| {
                    let mut states = StateSet::default();
                    if modal {
                        states.insert_item(State::Modal);
                    }
                    let mut object = mirror.edit(SENDER, path).unwrap();
                    object.index_card("", "", 0, Some((SENDER, parent)));
                    object.role(role.number());
                    object.states(states);
                    object.interfaces(Interfaces::default());
                };
                add("/0", "/page", Role::Dialog, is_modal);
                for level in 1..=levels {
                    let parent = format!("/{}", level - 1);
                    add(&format!("/{level}"), &parent, Role::Panel, false);
                }
                let id = |path: &str| mirror.id_of(SENDER, path).unwrap();
                let focus = id(&format!("/{levels}"));
                assert_eq!(web_document(&mirror, focus), Some(id("/page")));
                let expected = is_modal.then(|| id("/0"));
                assert_eq!(web_modal(&mirror, focus, id("/page")), expected, "{levels}");
            }
        }
    }
}
