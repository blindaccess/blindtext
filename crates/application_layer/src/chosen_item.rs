//! Which changes of selection are said while the focus stays in its place.

use accessible_mirror::{Mirror, navigation_target::desktop_window};
use domain::{ReferenceObject, Role};

use crate::known_objects::shell::name_application;

/// A GTK3 combo box is the grandparent of the button that receives focus.
const ANCESTOR_LEVELS: usize = 4;

/// Whether the choice is followed at once, or only if its owner answers that it has one of the roles.
#[derive(Clone, Copy, Debug)]
pub enum SelectionScope {
    Local,
    Asked(&'static [Role]),
}

/// Tells whether an object is known to be in another window than the focus.
#[must_use]
pub fn is_in_another_window(mirror: &Mirror, focus: (&str, &str), owner: (&str, &str)) -> bool {
    let window_of = |(bus, path)| desktop_window(mirror, mirror.id_of(bus, path)?);
    window_of(focus)
        .zip(window_of(owner))
        .is_some_and(|(focused, other)| focused != other)
}

/// The objects that have the focus inside, from the nearest one.
#[must_use]
pub fn ancestors_of<'m>(
    mirror: &'m Mirror,
    mut current: (&'m str, &'m str),
) -> [Option<(&'m str, &'m str)>; ANCESTOR_LEVELS] {
    let mut ancestors = [None; ANCESTOR_LEVELS];
    for slot in &mut ancestors {
        let Some(parent) = mirror.parent_of(current.0, current.1) else {
            break;
        };
        *slot = Some(parent);
        current = parent;
    }
    ancestors
}

/// Whether a change of selection is of the focus. What a page chooses elsewhere is not said.
#[must_use]
pub fn selection_scope(
    mirror: &Mirror,
    focus: (&str, &str),
    ancestors: &[Option<(&str, &str)>],
    from: ReferenceObject<'_>,
) -> Option<SelectionScope> {
    let place = (from.sender, from.path);
    if place == focus || ancestors.contains(&Some(place)) {
        return Some(SelectionScope::Local);
    }
    if from.sender != focus.0 || is_in_another_window(mirror, focus, place) {
        return None;
    }
    let role = mirror
        .id_of(from.sender, from.path)
        .and_then(|id| mirror.accessible_object(id))
        .map(|view| view.as_domain().role);
    // the name of the application may not be known yet
    let roles = browser_roles(mirror, from.sender).unwrap_or(&[Role::ListOfTabs]);
    match role {
        None | Some(Role::Unknown | Role::Invalid) => Some(SelectionScope::Asked(roles)),
        Some(role) => roles.contains(&role).then_some(SelectionScope::Local),
    }
}

/// What a browser may choose away from the focus. The suggestions of its address bar are not said.
#[must_use]
pub fn browser_roles(mirror: &Mirror, bus: &str) -> Option<&'static [Role]> {
    if is_chromium(mirror, bus) {
        return Some(&[Role::ListOfTabs, Role::Menu, Role::MenuPopup]);
    }
    let name = name_application(mirror, bus)?;
    let is_mozilla = ["firefox", "thunderbird"]
        .iter()
        .any(|browser| name.eq_ignore_ascii_case(browser));
    is_mozilla.then_some(&[Role::ListOfTabs])
}

/// Identifies the browser from the AT-SPI application root.
#[must_use]
pub fn is_chromium(mirror: &Mirror, bus: &str) -> bool {
    name_application(mirror, bus).is_some_and(|name| {
        ["chromium", "Chromium Web Browser", "Google Chrome"]
            .iter()
            .any(|browser| name.eq_ignore_ascii_case(browser))
    })
}

/// Strips only a measured memory suffix reported by Chromium.
#[must_use]
pub fn selection_title(name: &str, chromium: bool) -> &str {
    if chromium
        && let Some((title, suffix)) = name.rsplit_once(" - Memory usage - ")
        && !title.trim().is_empty()
        && let Some((number, unit)) = suffix.split_once(' ')
        && matches!(unit, "KB" | "MB" | "GB")
        && number
            .parse::<f64>()
            .is_ok_and(|value| value.is_finite() && value >= 0.0)
    {
        return title;
    }
    name
}

#[cfg(test)]
mod test_suite {
    use accessible_mirror::{
        LimitsMirror, PATH_ROOT, interfaces::Interfaces, test_objects::mirror_with,
    };
    use domain::StateSet;

    use super::*;

    // Another window of the same application may change its tab while the user is in this one.
    #[test]
    fn only_the_tabs_of_the_focused_window_are_said() {
        const BUS: &str = ":1.7";
        let mut mirror = Mirror::new(LimitsMirror::default()).unwrap();
        mirror.register_application(BUS).unwrap();
        for (path, role, parent) in [
            ("/root", Role::ApplicationInstance, "/registry"),
            ("/one", Role::Pane, "/root"),
            ("/one/tabs", Role::ListOfTabs, "/one"),
            ("/one/dialog", Role::Dialog, "/one"),
            ("/one/entry", Role::FieldOfText, "/one/dialog"),
            ("/two", Role::Pane, "/root"),
            ("/two/tabs", Role::ListOfTabs, "/two"),
        ] {
            let mut object = mirror.edit(BUS, path).unwrap();
            object.index_card("", "", 1, Some((BUS, parent)));
            object.role(role.number());
            object.states(StateSet::default());
            object.interfaces(Interfaces::default());
        }
        for (path, expected) in [("/one/tabs", true), ("/two/tabs", false)] {
            let from = ReferenceObject { sender: BUS, path };
            let scope = selection_scope(&mirror, (BUS, "/one/entry"), &[], from);
            let is_said = matches!(scope, Some(SelectionScope::Local));
            assert_eq!(is_said, expected, "{path}");
        }
    }

    // Suggestions are silent whether the reader already knows what their list is or has to ask.
    #[test]
    fn a_browser_says_the_same_choices_before_and_after_its_objects_are_known() {
        const BUS: &str = ":1.7";
        for (application, role, expected) in [
            ("Firefox", Role::FrameOfList, false),
            ("Firefox", Role::ListOfTabs, true),
            ("Thunderbird", Role::Menu, false),
            ("Chromium", Role::FrameOfList, false),
            ("Chromium", Role::Menu, true),
            ("", Role::ListOfTabs, true),
            ("", Role::Menu, false),
        ] {
            for known in [Role::Invalid, Role::Unknown, role] {
                let mut mirror =
                    mirror_with(BUS, PATH_ROOT, application, Role::ApplicationInstance);
                let mut list = mirror.edit(BUS, "/list").unwrap();
                list.index_card("", "", 0, Some((BUS, PATH_ROOT)));
                list.role(known.number());
                list.states(StateSet::default());
                list.interfaces(Interfaces::default());
                let from = ReferenceObject {
                    sender: BUS,
                    path: "/list",
                };
                let is_said = match selection_scope(&mirror, (BUS, "/entry"), &[], from) {
                    Some(SelectionScope::Local) => true,
                    Some(SelectionScope::Asked(roles)) => roles.contains(&role),
                    None => false,
                };
                assert_eq!(is_said, expected, "{application} {role:?} {known:?}");
            }
        }
    }

    // Preserve ordinary labels and titles from other providers.
    #[test]
    fn chromium_memory_suffix() {
        let name = "Trip choices - Memory usage - 22.7 MB";
        assert_eq!(selection_title(name, true), "Trip choices");
        assert_eq!(selection_title(name, false), name);
        for title in [
            "Memory usage",
            "Trip - Memory usage - high MB",
            "Plan - Memory usage - 4 MB left",
        ] {
            assert_eq!(selection_title(title, true), title);
        }
    }
}
