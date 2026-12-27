use std::io;

use domain::{ObjectId, State, is_role_window, object_current};
use infrastructure_atspi::access_path::AccessibleObject;
use infrastructure_atspi::component_parts::read_size_component;
use infrastructure_atspi::generated::constants::INTERFACE_ORG_A11Y_ATSPI_COMPONENT;
use infrastructure_atspi::input_event::ReferenceObject;
use infrastructure_atspi::mirror::{Mirror, table::option_flags};
use infrastructure_atspi::navigation_target::ancestor_nodes;
use infrastructure_atspi::service::ServiceMirror;
use messages::diagnostics::TYPE_FOCUS_SIZE_WINDOW;

use crate::diagnostics::output_result::Output;

mod coverage;

pub(super) fn dump_contents(
    output_result: &mut Output<'_>,
    service: &mut ServiceMirror,
    navigation_target: ObjectId,
) -> io::Result<()> {
    dump_size(output_result, service, navigation_target)?;
    coverage::dump_contents(output_result, service, navigation_target)
}

fn dump_size(
    output_result: &mut Output<'_>,
    service: &mut ServiceMirror,
    navigation_target: ObjectId,
) -> io::Result<()> {
    let Some(pane) = window_adjustable(service.mirror(), navigation_target) else {
        return Ok(());
    };
    match read_size_component(service.bus(), borrowed_value(&pane)) {
        Ok(extent) => output_result.text_line(
            TYPE_FOCUS_SIZE_WINDOW,
            &[
                ("ancho_px", i64::from(extent.width).into()),
                ("alto_px", i64::from(extent.high).into()),
            ],
        ),
        Err(_) => output_result.text_line(TYPE_FOCUS_SIZE_WINDOW, &[("disponible", false.into())]),
    }
}

fn window_adjustable(mirror: &Mirror, navigation_target: ObjectId) -> Option<AccessibleObject> {
    let application_layer = mirror.application_of(navigation_target)?;
    let pane = std::iter::once(navigation_target)
        .chain(ancestor_nodes(mirror, navigation_target))
        .filter_map(|id| mirror.accessible_object(id))
        .find(|view| view.application_layer == application_layer && is_role_window(view.role))?;
    if pane.defunct()
        || pane.obsolete(option_flags::OBSOLETE_STATES | option_flags::OBSOLETE_ROLE)
        || !object_current(pane.states)
        || !pane.states.includes(State::Resizable)
        || !pane.interfaces.has(INTERFACE_ORG_A11Y_ATSPI_COMPONENT)
    {
        return None;
    }
    reference(mirror, pane.id)
}

fn reference(mirror: &Mirror, id: ObjectId) -> Option<AccessibleObject> {
    let (sender, file_path) = mirror.reference(id)?;
    Some(AccessibleObject {
        sender: sender.to_owned(),
        file_path: file_path.to_owned(),
    })
}

fn borrowed_value(accessible_object: &AccessibleObject) -> ReferenceObject<'_> {
    ReferenceObject {
        sender: &accessible_object.sender,
        file_path: &accessible_object.file_path,
    }
}
