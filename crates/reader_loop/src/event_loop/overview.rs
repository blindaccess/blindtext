//! GNOME overview announcement based on the accessible panel's visibility.

use crate::LoopError;

use crate::applications::AppQueries;
use application_layer::{
    known_objects::shell::{is_empty_panel, is_object_internal_of_shell},
    marks::Stage,
    shell_overview::OverviewOpening,
};
use domain::{AccessibleEvent, AccessibleObject, Role, State};
use messages::environment::write_opening_view_general;

use super::ReaderLoop;

impl ReaderLoop {
    /// Says that the overview has just opened.
    pub(super) fn announce_view_general(
        &mut self,
        delivered_value: u64,
        opening: OverviewOpening,
    ) -> Result<(), LoopError> {
        let mirror = self.desk.live.service_ref().mirror();
        let Some(object_name) = mirror
            .accessible_object(opening.panel)
            .and_then(|view| view.as_domain().object_name)
        else {
            return Ok(());
        };
        self.desk.phrase.clear();
        write_opening_view_general(&mut self.desk.phrase, object_name, self.desk.language)?;
        let filtered = self.desk.marker.now_ns();
        let (cause, _) =
            self.open_announcement(delivered_value, filtered, Some(opening.received_message))?;
        self.desk.marker.stamp(Stage::FocusResolved, cause);
        self.say_first_part(cause)?;
        self.announcement
            .overview
            .note_announced(opening.panel, cause);
        Ok(())
    }
}

/// Discard known transition objects before replacing the current control.
pub(super) fn is_internal_focus(event: &AccessibleEvent<'_>, service: &AppQueries) -> bool {
    if !event.turns(State::Focused, true) {
        return false;
    }
    let bus = event.source.sender;
    let mirror = service.mirror();
    mirror
        .id_of(bus, event.source.path)
        .and_then(|id| mirror.accessible_object(id))
        .is_some_and(|view| is_focus_placeholder(service, bus, &view.as_domain()))
}

// Keep window activation separate from focus claims by a Gecko frame.
pub(super) fn is_focus_placeholder(
    service: &AppQueries,
    bus: &str,
    object: &AccessibleObject<'_>,
) -> bool {
    is_object_internal_of_shell(service.mirror(), bus, object)
        || is_gecko_focus_placeholder(service, bus, object)
}

// Gecko briefly focuses an empty GTK panel before the document control.
fn is_gecko_focus_placeholder(
    service: &AppQueries,
    bus: &str,
    object: &AccessibleObject<'_>,
) -> bool {
    use accessible_mirror::option_flags;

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
