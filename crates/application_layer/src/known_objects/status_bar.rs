//! The status bar of a window, with its own name or the ones of its parts.

use accessible_mirror::{Mirror, ViewObject, navigation_target::HEIGHT_MAXIMUM, option_flags};
use domain::{ObjectId, Role, State};
use messages::{
    command_notice::CommandNotice,
    language::SessionLanguage,
    screen_reader::sentence_cut,
    window_title::{write_empty_status_bar, write_status_bar},
};

/// How many parts of the status bar are said at most.
const MAXIMUM_PARTS: usize = 16;

/// Tells whether an object is inside a window and not in a dialog of it, also when its parent may be old.
#[must_use]
pub fn inside(mirror: &Mirror, view: &ViewObject<'_>, ancestor: ObjectId) -> bool {
    let mut current = view.as_domain().parent_node;
    for _ in 0..HEIGHT_MAXIMUM {
        match current {
            Some(id) if id == ancestor => return true,
            Some(id) => {
                let Some(view) = mirror.accessible_object(id) else {
                    return false;
                };
                if is_window_of_focus(view.role) {
                    return false;
                }
                current = view.as_domain().parent_node;
            }
            None => return false,
        }
    }
    false
}

/// Tells whether an object with this role is the window of what it has inside.
#[must_use]
pub const fn is_window_of_focus(role: Role) -> bool {
    matches!(
        role,
        Role::Pane | Role::Dialog | Role::WindowOfApplication | Role::Alert
    )
}

/// The visible status bar of a window, if the mirror knows it.
#[must_use]
pub fn status_bar_of<'a>(mirror: &'a Mirror, window: &ViewObject<'_>) -> Option<ViewObject<'a>> {
    mirror
        .objects_of(window.application_layer)
        .filter(|view| view.as_domain().role == Role::BarOfState && is_shown(view))
        .filter(|view| inside(mirror, view, window.id))
        // one that is surely on the screen goes before one that may be hidden
        .min_by_key(|view| view.obsolete(option_flags::OBSOLETE_STATES))
}

// Tell whether an object is not known to be hidden.
fn is_shown(view: &ViewObject<'_>) -> bool {
    !view.defunct()
        && (view.obsolete(option_flags::OBSOLETE_STATES)
            || view.states.includes(State::VisibleInScreen))
}

// Tell whether a part has something to say, or nobody knows it now.
fn has_text(view: &ViewObject<'_>) -> bool {
    view.obsolete(option_flags::OBSOLETE_NAME)
        || view.object_name.is_some_and(|name| !name.trim().is_empty())
}

/// The bar's children with a text, in screen order, and how many there are, which may be more.
fn parts_of(mirror: &Mirror, bar: &ViewObject<'_>) -> ([(u32, ObjectId); MAXIMUM_PARTS], usize) {
    let mut parts = [(0, bar.id); MAXIMUM_PARTS];
    let (mut length, mut total) = (0, 0);
    for child in mirror
        .objects_of(bar.application_layer)
        .filter(|view| view.as_domain().parent_node == Some(bar.id) && is_shown(view))
        .filter(has_text)
    {
        total += 1;
        let part = (child.index_in_parent.unwrap_or(u32::MAX), child.id);
        let place = parts[..length].partition_point(|earlier| *earlier < part);
        if place == MAXIMUM_PARTS {
            continue;
        }
        // the last one leaves its place when there are too many
        length = (length + 1).min(MAXIMUM_PARTS);
        parts[place..length].rotate_right(1);
        parts[place] = part;
    }
    (parts, total)
}

/// Tells whether what the bar says is not known now. Its own name is enough if it has one.
#[must_use]
pub fn is_in_doubt(mirror: &Mirror, bar: &ViewObject<'_>) -> bool {
    let is_old = bar.obsolete(option_flags::OBSOLETE_NAME);
    if !is_old && has_text(bar) {
        return false;
    }
    let (parts, total) = parts_of(mirror, bar);
    let parts = parts.iter().take(total).map(|(_, id)| *id);
    std::iter::once(bar.id)
        .chain(parts)
        .filter_map(|id| mirror.accessible_object(id))
        .any(|view| view.obsolete(option_flags::OBSOLETE_NAME))
}

/// Writes the bar, or that it cannot be read now: another question may be before it in the phrase.
///
/// # Errors
///
/// If the phrase cannot be written.
pub fn write_known_bar(
    destination: &mut impl std::fmt::Write,
    mirror: &Mirror,
    bar: &ViewObject<'_>,
    language: SessionLanguage,
) -> std::fmt::Result {
    if is_in_doubt(mirror, bar) {
        return destination.write_str(CommandNotice::Unavailable.text(language));
    }
    write_bar(destination, mirror, bar, language)
}

/// Writes the name of the bar or, if it has none, the ones of its parts.
///
/// # Errors
///
/// If the phrase cannot be written.
pub fn write_bar(
    destination: &mut impl std::fmt::Write,
    mirror: &Mirror,
    bar: &ViewObject<'_>,
    language: SessionLanguage,
) -> std::fmt::Result {
    let own = bar.as_domain().object_name;
    if own.is_some_and(|name| !name.trim().is_empty()) {
        return write_status_bar(destination, own.into_iter(), language);
    }
    let (parts, total) = parts_of(mirror, bar);
    if total == 0 {
        return write_empty_status_bar(destination, language);
    }
    let names = parts
        .iter()
        .take(total)
        .filter_map(|(_, id)| mirror.accessible_object(*id))
        .filter_map(|view| view.as_domain().object_name);
    write_status_bar(destination, names, language)?;
    if total > MAXIMUM_PARTS {
        destination.write_str(sentence_cut(language))?;
    }
    Ok(())
}

#[cfg(test)]
mod test_suite {
    use accessible_mirror::{LimitsMirror, interfaces::Interfaces};
    use domain::StateSet;

    use super::*;

    const SENDER: &str = ":1.7";

    // A dialog hangs from the main window, and what it has is not of that window.
    #[test]
    fn what_a_dialog_has_is_not_of_the_window_behind() {
        let mut mirror = Mirror::new(LimitsMirror::default()).unwrap();
        mirror.register_application(SENDER).unwrap();
        for (path, parent, role) in [
            ("/window", "/application", Role::Pane),
            ("/panel", "/window", Role::Panel),
            ("/own", "/panel", Role::BarOfState),
            ("/dialog", "/panel", Role::Dialog),
            ("/other", "/dialog", Role::BarOfState),
        ] {
            let mut object = mirror.edit(SENDER, path).unwrap();
            object.index_card("", "", 0, Some((SENDER, parent)));
            object.role(role.number());
            object.states(StateSet::default());
            object.interfaces(Interfaces::default());
        }
        let id = |path| mirror.id_of(SENDER, path).unwrap();
        let is_inside = |path, window| {
            let view = mirror.accessible_object(id(path)).unwrap();
            inside(&mirror, &view, id(window))
        };
        assert!(is_inside("/own", "/window") && is_inside("/other", "/dialog"));
        assert!(!is_inside("/other", "/window") && !is_inside("/own", "/dialog"));
    }
}
