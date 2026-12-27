use domain::{ObjectId, Role, object_current};
use infrastructure_atspi::generated::constants::INTERFACE_ORG_A11Y_ATSPI_DOCUMENT;
use infrastructure_atspi::mirror::{Mirror, table::option_flags};

use super::super::descendant::ancestor_check;

pub(super) fn document_of_event(
    mirror: &Mirror,
    navigation_target: ObjectId,
    origin_state: Option<ObjectId>,
    active_state: Option<ObjectId>,
) -> Option<ObjectId> {
    origin_state
        .filter(|accessible_object| allows_document(mirror, navigation_target, *accessible_object))
        .or_else(|| {
            active_state.filter(|accessible_object| {
                allows_document(mirror, navigation_target, *accessible_object)
            })
        })
}

pub(super) fn allows_document(
    mirror: &Mirror,
    navigation_target: ObjectId,
    document_value: ObjectId,
) -> bool {
    let Some(view) = mirror.accessible_object(navigation_target) else {
        return false;
    };
    !view.obsolete(option_flags::OBSOLETE_ROLE)
        && !view.role.is_private()
        && mirror
            .accessible_object(document_value)
            .is_some_and(|view| {
                object_current(view.states)
                    && !view.obsolete(option_flags::OBSOLETE_INTERFACES)
                    && view.interfaces.has(INTERFACE_ORG_A11Y_ATSPI_DOCUMENT)
            })
        && (navigation_target == document_value
            || ancestor_check(mirror, document_value, navigation_target))
}

// A paragraph of the focused editor signals the change, and the mirror may not know it yet.
pub(super) fn selection_in_editor(
    mirror: &Mirror,
    focus: ObjectId,
    origin_state: Option<ObjectId>,
) -> bool {
    let inside = |origin| ancestor_check(mirror, focus, origin);
    origin_state == Some(focus)
        || mirror.accessible_object(focus).is_some_and(|view| {
            (view.role == Role::DocumentWeb || origin_state.is_none_or(inside))
                && view.states.includes(domain::State::Editable)
                && object_current(view.states)
                && !view.obsolete(option_flags::OBSOLETE_ROLE | option_flags::OBSOLETE_STATES)
        })
}
