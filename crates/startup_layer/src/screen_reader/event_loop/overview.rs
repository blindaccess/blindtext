//! GNOME overview announcement based on the accessible panel's visibility.

use std::error::Error;
use std::time::Instant;

use domain::{
    AccessibleObject, ObjectId, Role, State, is_gnome_shell, is_role_window, is_view_general,
};
use infrastructure_atspi::input_event::AtspiEvent;
use infrastructure_atspi::mirror::Mirror;
use infrastructure_atspi::service::ServiceMirror;
use infrastructure_atspi::traversal_live::PATH_ROOT;
use messages::environment::{search, write_opening_view_general};
use messages::language::SessionLanguage;

use super::ReaderLoop;
use crate::screen_reader::stages::Stage;

#[derive(Clone, Copy)]
pub(super) struct OpeningViewGeneral {
    panel: ObjectId,
    received_message: Instant,
}

#[derive(Default)]
pub(super) struct ViewGeneral {
    announced: Option<ObjectId>,
    opening: Option<OpeningViewGeneral>,
}

impl ViewGeneral {
    pub(super) fn observe(
        &mut self,
        input_event: &AtspiEvent<'_>,
        mirror: &Mirror,
        received_message: Instant,
    ) {
        if (
            input_event.class_kind,
            input_event.value_type,
            input_event.detail,
        ) != ("Object", "StateChanged", "showing")
        {
            return;
        }
        let bus = input_event.accessible_object.sender;
        let Some(view) = mirror
            .id_de(bus, input_event.accessible_object.file_path)
            .and_then(|id| mirror.accessible_object(id))
            .filter(|view| !view.defunct())
            .map(|view| view.as_domain())
        else {
            return;
        };
        if !is_view_general(name_application(mirror, bus), view.role, view.object_name) {
            return;
        }
        match input_event.data1 {
            1 => self.update_visibility(view.id, true, received_message),
            0 => self.update_visibility(view.id, false, received_message),
            _ => {}
        }
    }

    fn update_visibility(&mut self, panel: ObjectId, visible: bool, received_message: Instant) {
        if visible {
            if self.announced != Some(panel) {
                self.opening = Some(OpeningViewGeneral {
                    panel,
                    received_message,
                });
            }
        } else {
            self.opening.take_if(|opening| opening.panel == panel);
            self.announced.take_if(|id| *id == panel);
        }
    }

    pub(super) fn take_opening(&mut self) -> Option<OpeningViewGeneral> {
        self.opening.take()
    }

    pub(super) const fn announced(&self) -> Option<ObjectId> {
        self.announced
    }
}

impl ReaderLoop {
    pub(super) fn announce_view_general(
        &mut self,
        delivered_value: u64,
        opening: OpeningViewGeneral,
    ) -> Result<(), Box<dyn Error>> {
        let mirror = self.live.service_ref().mirror();
        let Some(object_name) = mirror
            .accessible_object(opening.panel)
            .and_then(|view| view.as_domain().object_name)
        else {
            return Ok(());
        };
        self.phrase.clear();
        write_opening_view_general(&mut self.phrase, object_name, self.voice.language())?;
        let filtered = self.indicator.now_ns();
        let (cause, _) =
            self.open_announcement(delivered_value, filtered, Some(opening.received_message))?;
        self.indicator.stamp(Stage::FocusResolved, cause);
        self.say_first_part(cause)?;
        self.announcement.overview.announced = Some(opening.panel);
        Ok(())
    }
}

pub(super) fn name_application<'a>(mirror: &'a Mirror, bus: &str) -> Option<&'a str> {
    let root = mirror
        .accessible_object(mirror.id_de(bus, PATH_ROOT)?)?
        .as_domain();
    (root.role == Role::ApplicationInstance)
        .then_some(root.object_name)
        .flatten()
}

/// Discard known transition objects before replacing the current control.
pub(super) fn is_internal_focus(input_event: &AtspiEvent<'_>, service: &ServiceMirror) -> bool {
    if (
        input_event.class_kind,
        input_event.value_type,
        input_event.detail,
        input_event.data1,
    ) != ("Object", "StateChanged", "focused", 1)
    {
        return false;
    }
    let bus = input_event.accessible_object.sender;
    let mirror = service.mirror();
    mirror
        .id_de(bus, input_event.accessible_object.file_path)
        .and_then(|id| mirror.accessible_object(id))
        .is_some_and(|view| is_focus_placeholder(service, bus, &view.as_domain()))
}

// Preserve named panels, descriptions and containers with children.
fn is_empty_panel(object: &AccessibleObject<'_>) -> bool {
    object.role == Role::Panel
        && object.amount_children == Some(0)
        && object.object_name.is_none_or(str::is_empty)
        && object.details.is_none_or(str::is_empty)
}

// Keep window activation separate from focus claims by a Gecko frame.
pub(super) fn is_focus_placeholder(
    service: &ServiceMirror,
    bus: &str,
    object: &AccessibleObject<'_>,
) -> bool {
    is_object_internal_of_shell(service.mirror(), bus, object)
        || is_gecko_focus_placeholder(service, bus, object)
}

// Gecko briefly focuses an empty GTK panel before the document control.
fn is_gecko_focus_placeholder(
    service: &ServiceMirror,
    bus: &str,
    object: &AccessibleObject<'_>,
) -> bool {
    use infrastructure_atspi::mirror::table::option_flags;

    let mirror = service.mirror();
    let panel = is_empty_panel(object)
        && mirror.accessible_object(object.id).is_some_and(|view| {
            !view.obsolete(
                option_flags::OBSOLETE_ATTRIBUTES
                    | option_flags::OBSOLETE_NAME
                    | option_flags::OBSOLETE_DESCRIPTION,
            )
        })
        && mirror
            .attributes(object.id)
            .and_then(|attributes| attributes.retrieve_value("toolkit"))
            == Some("gtk");
    (panel || object.role == Role::Pane) && super::gecko::is_gecko(service, bus)
}

// Ignore unnamed GNOME Shell transition objects.
pub(super) fn is_object_internal_of_shell(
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

pub(super) fn is_frame(accessible_object: &AccessibleObject<'_>) -> bool {
    is_role_window(accessible_object.role) && accessible_object.object_name == Some("Main stage")
}

pub(super) fn panel_en(
    mirror: &Mirror,
    ancestor_nodes: &[ObjectId],
    bus: &str,
) -> Option<ObjectId> {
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

pub(super) fn name_of_focus<'a>(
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

    #[test]
    fn each_opening_is_announced_and_discarded_if_panel_hides() {
        let panel = ObjectId::new_item(1).unwrap();
        let currently = Instant::now();
        let mut view = ViewGeneral::default();
        view.update_visibility(panel, true, currently);
        assert_eq!(
            view.take_opening().map(|opening| opening.panel),
            Some(panel)
        );
        view.announced = Some(panel);
        view.update_visibility(panel, true, currently);
        assert!(view.take_opening().is_none());
        view.update_visibility(panel, false, currently);
        assert_eq!(view.announced(), None);
        view.update_visibility(panel, true, currently);
        assert!(view.take_opening().is_some());
        view.update_visibility(panel, true, currently);
        view.update_visibility(panel, false, currently);
        assert!(view.take_opening().is_none());
    }

    fn mirror_of_shell(bus: &str) -> Mirror {
        let mut mirror = Mirror::new_item(infrastructure_atspi::mirror::LimitsMirror {
            applications: 1,
            objects_per_application: 4,
            bytes_arena: 4096,
        })
        .unwrap();
        mirror.register_application(bus).unwrap();
        let mut root = mirror.edit(bus, PATH_ROOT).unwrap();
        root.index_card("gnome-shell", "", 1, Some((bus, "/org/a11y/atspi/null")));
        root.role(Role::ApplicationInstance.input_value());
        root.states(domain::StateSet::default());
        root.interfaces(infrastructure_atspi::mirror::interfaces::Interfaces::default());
        mirror
    }

    // Keep meaningful panel focus available to the reader.
    #[test]
    fn panel_content_prevents_focus_suppression() {
        let bus = ":1.5";
        let mut mirror = mirror_of_shell(bus);
        let mut panel = mirror.edit(bus, "/panel").unwrap();
        panel.index_card("", "", 0, Some((bus, PATH_ROOT)));
        panel.role(Role::Panel.input_value());
        panel.states(domain::StateSet::default());
        panel.interfaces(infrastructure_atspi::mirror::interfaces::Interfaces::default());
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
        panel.role(Role::Panel.input_value());
        let mut states = domain::StateSet::default();
        states.insert_item(State::Focusable);
        states.insert_item(State::Focused);
        panel.states(states);
        panel.interfaces(infrastructure_atspi::mirror::interfaces::Interfaces::default());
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
        panel.role(Role::Panel.input_value());
        panel.states(domain::StateSet::default());
        panel.interfaces(infrastructure_atspi::mirror::interfaces::Interfaces::default());
        let panel = panel.id().unwrap();
        let mut data_field = mirror.edit(bus, "/buscar").unwrap();
        data_field.index_card("", "", 0, Some((bus, "/vista")));
        data_field.role(Role::TextContent.input_value());
        let mut states = domain::StateSet::default();
        states.insert_item(State::Editable);
        data_field.states(states);
        data_field.interfaces(infrastructure_atspi::mirror::interfaces::Interfaces::default());
        let id = data_field.id().unwrap();
        let data_field = mirror.accessible_object(id).unwrap().as_domain();
        let context = panel_en(&mirror, &[panel], bus);
        assert_eq!(context, Some(panel));
        assert_eq!(
            name_of_focus(context, &data_field, SessionLanguage::Spanish),
            Some("Buscar")
        );
        assert_eq!(
            name_of_focus(None, &data_field, SessionLanguage::Spanish),
            None
        );
        assert_eq!(panel_en(&mirror, &[], bus), None);
        assert_eq!(panel_en(&mirror, &[panel], ":1.6"), None);
        let mut data_field = data_field;
        data_field.object_name = Some("Buscar aplicaciones");
        assert_eq!(
            name_of_focus(context, &data_field, SessionLanguage::Spanish),
            Some("Buscar aplicaciones")
        );
    }
}
