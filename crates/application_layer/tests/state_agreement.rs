//! regressions of spoken agreement without mutating the state mirror.

#![forbid(unsafe_code)]

use domain::{Role, State};
use messages::text_state_for_role;

#[test]
fn matches_variable_states_to_feminine_and_masculine_roles() {
    assert_eq!(
        text_state_for_role(State::Marked, Role::CheckboxOfVerification),
        Some("marcada")
    );
    assert_eq!(
        text_state_for_role(State::Busy, Role::AccessibleImage),
        Some("ocupada")
    );
    assert_eq!(
        text_state_for_role(State::ExpandedState, Role::Pane),
        Some("expandida")
    );
    assert_eq!(
        text_state_for_role(State::Picked, Role::ControlButton),
        Some("seleccionado")
    );
    assert_eq!(
        text_state_for_role(State::Pressed, Role::ElementOfList),
        Some("presionado")
    );
}

#[test]
fn preserves_invariant_forms_and_omits_internal_states() {
    assert_eq!(
        text_state_for_role(State::Editable, Role::Pane),
        Some("editable")
    );
    assert_eq!(
        text_state_for_role(State::Modal, Role::CheckboxOfVerification),
        Some("modal")
    );
    assert_eq!(
        text_state_for_role(State::SelectionMultiple, Role::Grid),
        Some("selección múltiple")
    );
    assert_eq!(text_state_for_role(State::Focused, Role::Pane), None);
    assert_eq!(
        text_state_for_role(State::EnabledState, Role::CheckboxOfVerification),
        None
    );
}

#[test]
fn unknown_role_keeps_base_shape() {
    assert_eq!(
        text_state_for_role(State::Marked, Role::NoRecognized(500)),
        Some("marcado")
    );
}
