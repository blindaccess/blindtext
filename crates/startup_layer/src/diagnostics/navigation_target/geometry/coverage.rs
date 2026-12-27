use std::io;

use domain::ObjectId;
use infrastructure_atspi::access_path::AccessibleObject;
use infrastructure_atspi::component_parts::{read_center, read_layer, read_path_in_point};
use infrastructure_atspi::generated::constants::INTERFACE_ORG_A11Y_ATSPI_COMPONENT;
use infrastructure_atspi::mirror::{Mirror, ViewObject, table::option_flags};
use infrastructure_atspi::service::ServiceMirror;
use messages::diagnostics::TYPE_FOCUS_CENTER_COVERED;

use super::{borrowed_value, reference};
use crate::diagnostics::output_result::Output;

struct PlanCoverage {
    navigation_target: ObjectId,
    parent_node: ObjectId,
    accessible_object: AccessibleObject,
    container: AccessibleObject,
}

pub(super) fn dump_contents(
    output_result: &mut Output<'_>,
    service: &mut ServiceMirror,
    navigation_target: ObjectId,
) -> io::Result<()> {
    let Some(covered) = coverage(service, navigation_target) else {
        return Ok(());
    };
    let object_name = service
        .mirror()
        .accessible_object(covered)
        .and_then(|view| view.as_domain().object_name)
        .unwrap_or_default();
    output_result.text_line(
        TYPE_FOCUS_CENTER_COVERED,
        &[
            ("objeto", i64::from(covered.input_value()).into()),
            ("nombre", object_name.into()),
        ],
    )
}

fn coverage(service: &mut ServiceMirror, navigation_target: ObjectId) -> Option<ObjectId> {
    let plan = prepare(service.mirror(), navigation_target)?;
    let id = object_in_center(service, &plan)?;
    let covered = reference(service.mirror(), id)?;
    let layer_current =
        read_layer(service.bus(), borrowed_value(&plan.accessible_object)).ok()??;
    let layer_covered = read_layer(service.bus(), borrowed_value(&covered)).ok()??;
    (layer_covered > layer_current).then_some(id)
}

fn prepare(mirror: &Mirror, navigation_target: ObjectId) -> Option<PlanCoverage> {
    let current_item = mirror.accessible_object(navigation_target)?;
    let parent_node = current_item.as_domain().parent_node?;
    if !is_component(current_item)
        || !is_component(mirror.accessible_object(parent_node)?)
        || !mirror
            .objects_of(current_item.application_layer)
            .any(|view| candidate_option(view, navigation_target, parent_node))
    {
        return None;
    }
    Some(PlanCoverage {
        navigation_target,
        parent_node,
        accessible_object: reference(mirror, navigation_target)?,
        container: reference(mirror, parent_node)?,
    })
}

fn object_in_center(service: &mut ServiceMirror, plan: &PlanCoverage) -> Option<ObjectId> {
    let point = read_center(service.bus(), borrowed_value(&plan.accessible_object)).ok()??;
    let file_path =
        read_path_in_point(service.bus(), borrowed_value(&plan.container), point).ok()??;
    let mirror = service.mirror();
    let id = mirror.id_de(&plan.accessible_object.sender, &file_path)?;
    candidate_option(
        mirror.accessible_object(id)?,
        plan.navigation_target,
        plan.parent_node,
    )
    .then_some(id)
}

fn candidate_option(
    view: ViewObject<'_>,
    navigation_target: ObjectId,
    parent_node: ObjectId,
) -> bool {
    let accessible_object = view.as_domain();
    view.id != navigation_target
        && accessible_object.parent_node == Some(parent_node)
        && is_component(view)
        && !view.obsolete(option_flags::OBSOLETE_STATES)
        && accessible_object.is_opaque_in_screen()
}

fn is_component(view: ViewObject<'_>) -> bool {
    !view.defunct()
        && !view.obsolete(option_flags::OBSOLETE_INTERFACES)
        && view.interfaces.has(INTERFACE_ORG_A11Y_ATSPI_COMPONENT)
}
