//! Handle native Gecko menus that open without activating another window.

use domain::{ObjectId, Role, State, object_current};
use infrastructure_atspi::input_event::{AtspiEvent, ReferenceObject};
use infrastructure_atspi::mirror::Mirror;
use infrastructure_atspi::navigation_target::find_document;
use infrastructure_atspi::service::ServiceMirror;

// Identify the application from its declared toolkit.
pub(super) fn is_gecko(service: &ServiceMirror, bus: &str) -> bool {
    service
        .label_of(bus)
        .and_then(|label| label.toolkit())
        .is_some_and(|toolkit| toolkit.eq_ignore_ascii_case("Gecko"))
}

// Leave web menus to the document and ignore closed or stale popups.
pub(super) fn menu_shown(
    service: &ServiceMirror,
    event: &AtspiEvent<'_>,
    current_item: ReferenceObject<'_>,
) -> bool {
    let source = event.accessible_object;
    if event.data1 != 1 || !is_gecko(service, source.sender) {
        return false;
    }
    let mirror = service.mirror();
    let Some(focus) = mirror.id_de(current_item.sender, current_item.file_path) else {
        return false;
    };
    mirror
        .id_de(source.sender, source.file_path)
        .and_then(|id| mirror.accessible_object(id))
        .is_some_and(|view| {
            matches!(view.as_domain().role, Role::Menu | Role::MenuPopup)
                && object_current(view.states)
                && view.states.includes(State::VisibleInScreen)
                && is_native_menu(mirror, view.id, focus)
        })
}

// Stop at a web document before considering the browser frame.
pub(super) fn is_native_menu(mirror: &Mirror, menu: ObjectId, focus: ObjectId) -> bool {
    let Some(frame) = find_document(mirror, menu, |view| {
        matches!(view.role, Role::Pane | Role::DocumentWeb)
    }) else {
        return false;
    };
    mirror
        .accessible_object(frame)
        .is_some_and(|view| view.role == Role::Pane)
        && (frame == focus || super::descendant::ancestor_check(mirror, frame, focus))
}
