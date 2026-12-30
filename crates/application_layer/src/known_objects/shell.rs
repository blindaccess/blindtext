//! The objects of GNOME Shell and the empty panels that take the focus only for a moment.

use accessible_mirror::{Mirror, PATH_ROOT};
use domain::{
    AccessibleObject, ObjectId, Role, State, is_gnome_shell, is_role_window, is_view_general,
};
use messages::{environment::search, language::SessionLanguage};

/// The name of the application that is in a bus.
#[must_use]
pub fn name_application<'a>(mirror: &'a Mirror, bus: &str) -> Option<&'a str> {
    let root = mirror
        .accessible_object(mirror.id_of(bus, PATH_ROOT)?)?
        .as_domain();
    (root.role == Role::ApplicationInstance)
        .then_some(root.object_name)
        .flatten()
}

/// Tells whether a panel has nothing to say: no name, no description and no children.
#[must_use]
pub fn is_empty_panel(object: &AccessibleObject<'_>) -> bool {
    object.role == Role::Panel
        && object.amount_children == Some(0)
        && object.object_name.is_none_or(str::is_empty)
        && object.details.is_none_or(str::is_empty)
}

/// Tells whether an object of GNOME Shell only has the focus on the way to another one.
#[must_use]
pub fn is_object_internal_of_shell(
    mirror: &Mirror,
    bus: &str,
    accessible_object: &AccessibleObject<'_>,
) -> bool {
    let panel_anonymous = accessible_object.role == Role::Panel
        && accessible_object
            .object_name
            .is_none_or(|object_name| object_name.trim().is_empty());
    (is_frame(accessible_object) || panel_anonymous)
        && is_gnome_shell(name_application(mirror, bus))
}

/// Tells whether a window is the background of GNOME Shell.
#[must_use]
pub fn is_frame(accessible_object: &AccessibleObject<'_>) -> bool {
    is_role_window(accessible_object.role) && accessible_object.object_name == Some("Main stage")
}

/// The panel of the overview among the ancestors of an object.
#[must_use]
pub fn panel_in(mirror: &Mirror, ancestor_nodes: &[ObjectId], bus: &str) -> Option<ObjectId> {
    let application_layer = name_application(mirror, bus);
    if !is_gnome_shell(application_layer) {
        return None;
    }
    ancestor_nodes
        .iter()
        .filter_map(|&id| mirror.accessible_object(id))
        .map(|view| view.as_domain())
        .find(|ancestor| is_view_general(application_layer, ancestor.role, ancestor.object_name))
        .map(|ancestor| ancestor.id)
}

/// The name of the focus. The search of the overview has none, so it gets one.
#[must_use]
pub fn name_of_focus<'a>(
    panel_view_general: Option<ObjectId>,
    accessible_object: &AccessibleObject<'a>,
    language: SessionLanguage,
) -> Option<&'a str> {
    accessible_object
        .object_name
        .filter(|object_name| !object_name.trim().is_empty())
        .or_else(|| {
            (panel_view_general.is_some()
                && matches!(
                    accessible_object.role,
                    Role::TextContent | Role::FieldOfText
                )
                && accessible_object.states.includes(State::Editable))
            .then_some(search(language))
        })
}

#[cfg(test)]
mod test_suite {
    use super::*;

    fn mirror_of_shell(bus: &str) -> Mirror {
        let mut mirror = Mirror::new(accessible_mirror::LimitsMirror {
            applications: 1,
            objects_per_application: 4,
            bytes_arena: 4096,
        })
        .unwrap();
        mirror.register_application(bus).unwrap();
        let mut root = mirror.edit(bus, PATH_ROOT).unwrap();
        root.index_card("gnome-shell", "", 1, Some((bus, "/org/a11y/atspi/null")));
        root.role(Role::ApplicationInstance.number());
        root.states(domain::StateSet::default());
        root.interfaces(accessible_mirror::interfaces::Interfaces::default());
        mirror
    }

    // Keep meaningful panel focus available to the reader.
    #[test]
    fn panel_content_prevents_focus_suppression() {
        let bus = ":1.5";
        let mut mirror = mirror_of_shell(bus);
        let mut panel = mirror.edit(bus, "/panel").unwrap();
        panel.index_card("", "", 0, Some((bus, PATH_ROOT)));
        panel.role(Role::Panel.number());
        panel.states(domain::StateSet::default());
        panel.interfaces(accessible_mirror::interfaces::Interfaces::default());
        let id = panel.id().unwrap();
        let mut object = mirror.accessible_object(id).unwrap().as_domain();
        assert!(is_empty_panel(&object));
        object.object_name = Some("Schedule");
        assert!(!is_empty_panel(&object));
        object.object_name = None;
        object.details = Some("Departure times");
        assert!(!is_empty_panel(&object));
        object.details = None;
        object.amount_children = Some(1);
        assert!(!is_empty_panel(&object));
        object.amount_children = None;
        assert!(!is_empty_panel(&object));
    }

    #[test]
    fn shell_anonymous_panel_is_internal_even_when_focused() {
        let bus = ":1.5";
        let mut mirror = mirror_of_shell(bus);
        let mut panel = mirror.edit(bus, "/panel").unwrap();
        panel.index_card("", "", 0, Some((bus, PATH_ROOT)));
        panel.role(Role::Panel.number());
        let mut states = domain::StateSet::default();
        states.insert_item(State::Focusable);
        states.insert_item(State::Focused);
        panel.states(states);
        panel.interfaces(accessible_mirror::interfaces::Interfaces::default());
        let id = panel.id().unwrap();
        let mut accessible_object = mirror.accessible_object(id).unwrap().as_domain();
        assert!(is_object_internal_of_shell(
            &mirror,
            bus,
            &accessible_object
        ));
        assert!(!is_object_internal_of_shell(
            &mirror,
            ":1.6",
            &accessible_object
        ));
        accessible_object.object_name = Some("Overview");
        assert!(!is_object_internal_of_shell(
            &mirror,
            bus,
            &accessible_object
        ));
    }

    #[test]
    fn shell_search_offers_only_one_name() {
        let bus = ":1.5";
        let mut mirror = mirror_of_shell(bus);
        let mut panel = mirror.edit(bus, "/vista").unwrap();
        panel.index_card("Overview", "", 1, Some((bus, "/org/a11y/atspi/null")));
        panel.role(Role::Panel.number());
        panel.states(domain::StateSet::default());
        panel.interfaces(accessible_mirror::interfaces::Interfaces::default());
        let panel = panel.id().unwrap();
        let mut data_field = mirror.edit(bus, "/buscar").unwrap();
        data_field.index_card("", "", 0, Some((bus, "/vista")));
        data_field.role(Role::TextContent.number());
        let mut states = domain::StateSet::default();
        states.insert_item(State::Editable);
        data_field.states(states);
        data_field.interfaces(accessible_mirror::interfaces::Interfaces::default());
        let id = data_field.id().unwrap();
        let data_field = mirror.accessible_object(id).unwrap().as_domain();
        let context = panel_in(&mirror, &[panel], bus);
        assert_eq!(context, Some(panel));
        assert_eq!(
            name_of_focus(context, &data_field, SessionLanguage::Spanish),
            Some("Buscar")
        );
        assert_eq!(
            name_of_focus(None, &data_field, SessionLanguage::Spanish),
            None
        );
        assert_eq!(panel_in(&mirror, &[], bus), None);
        assert_eq!(panel_in(&mirror, &[panel], ":1.6"), None);
        let mut data_field = data_field;
        data_field.object_name = Some("Buscar aplicaciones");
        assert_eq!(
            name_of_focus(context, &data_field, SessionLanguage::Spanish),
            Some("Buscar aplicaciones")
        );
    }
}
