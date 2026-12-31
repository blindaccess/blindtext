//! Spoken text for accessibility states.

use crate::language::SessionLanguage;
use domain::{Role, State};

/// Expresses the change of a window that is minimized or restored.
#[must_use]
pub const fn window_minimization_text(minimized: bool, language: SessionLanguage) -> &'static str {
    if minimized {
        language.text("ventana minimizada", "window minimized")
    } else {
        language.text("ventana restaurada", "window restored")
    }
}

const STATE_COUNT: usize = State::OnlyReading.item_index() as usize + 1;

// States used only for decisions have no spoken label.
const STATE_NAMES: [Option<(&str, &str)>; STATE_COUNT] = {
    let mut labels = [None; STATE_COUNT];
    labels[State::Busy.item_index() as usize] = Some(("ocupado", "busy"));
    labels[State::Marked.item_index() as usize] = Some(("marcado", "checked"));
    labels[State::Collapsed.item_index() as usize] = Some(("contraído", "collapsed"));
    labels[State::Editable.item_index() as usize] = Some(("editable", "editable"));
    labels[State::ExpandedState.item_index() as usize] = Some(("expandido", "expanded"));
    labels[State::Horizontal.item_index() as usize] = Some(("horizontal", "horizontal"));
    labels[State::Minimized.item_index() as usize] = Some(("minimizado", "minimized"));
    labels[State::Modal.item_index() as usize] = Some(("modal", "modal"));
    labels[State::SeveralLines.item_index() as usize] = Some(("varias líneas", "multiline"));
    labels[State::SelectionMultiple.item_index() as usize] =
        Some(("selección múltiple", "multiselect"));
    labels[State::Pressed.item_index() as usize] = Some(("presionado", "pressed"));
    labels[State::Picked.item_index() as usize] = Some(("seleccionado", "selected"));
    labels[State::Vertical.item_index() as usize] = Some(("vertical", "vertical"));
    labels[State::Indeterminate.item_index() as usize] =
        Some(("parcialmente marcado", "partially checked"));
    labels[State::Mandatory.item_index() as usize] = Some(("obligatorio", "required"));
    labels[State::Truncated.item_index() as usize] = Some(("truncado", "truncated"));
    labels[State::InputInvalidates.item_index() as usize] =
        Some(("valor inválido", "invalid value"));
    labels[State::AllowsAutocomplete.item_index() as usize] =
        Some(("con autocompletado", "has autocomplete"));
    labels[State::Defaulted.item_index() as usize] = Some(("predeterminado", "default"));
    labels[State::Visited.item_index() as usize] = Some(("visitado", "visited"));
    labels[State::HasMenuPopup.item_index() as usize] = Some(("con menú", "has popup"));
    labels[State::OnlyReading.item_index() as usize] = Some(("solo lectura", "read-only"));
    labels
};

/// Returns the Spanish label of a spoken state.
#[must_use]
pub const fn text_state(current_status: State) -> Option<&'static str> {
    state_text(SessionLanguage::Spanish, current_status)
}

pub(crate) const fn state_text(
    language: SessionLanguage,
    current_status: State,
) -> Option<&'static str> {
    let index = current_status.item_index() as usize;
    if index < STATE_COUNT
        && let Some((spanish, english)) = STATE_NAMES[index]
    {
        Some(language.text(spanish, english))
    } else {
        None
    }
}

/// returns the text of a state that is said by its absence, or `None` when its absence is not said.
/// an unchecked checkbox says «no marcado»; a control without sensitivity, «no disponible»; «no
/// seleccionado» and «no presionado» are only said when the state is removed from the focused
/// object.
#[must_use]
pub const fn text_state_absent(current_status: State) -> Option<&'static str> {
    absent_state_text(SessionLanguage::Spanish, current_status)
}

pub(crate) const fn absent_state_text(
    language: SessionLanguage,
    current_status: State,
) -> Option<&'static str> {
    match current_status {
        State::Marked => Some(language.text("no marcado", "not checked")),
        State::Sensitive => Some(language.text("no disponible", "unavailable")),
        State::Picked => Some(language.text("no seleccionado", "not selected")),
        State::Pressed => Some(language.text("no presionado", "not pressed")),
        _ => None,
    }
}

/// like [`text_state_absent`], with the role's agreement.
#[must_use]
pub const fn text_state_absent_for_role(current_status: State, role: Role) -> Option<&'static str> {
    match (current_status, role_is_feminine(role)) {
        (State::Marked, true) => Some("no marcada"),
        (State::Picked, true) => Some("no seleccionada"),
        (State::Pressed, true) => Some("no presionada"),
        _ => text_state_absent(current_status),
    }
}

/// A progress bar in this state does not know how much is left, and has no mark.
pub(crate) const fn unknown_progress(
    language: SessionLanguage,
    current_status: State,
    role: Role,
) -> Option<&'static str> {
    match (current_status, role) {
        (State::Indeterminate, Role::BarOfProgress) => {
            Some(language.text("indeterminada", "indeterminate"))
        }
        _ => None,
    }
}

/// The states whose adjective changes with a feminine role.
const FEMININE_STATE_NAMES: [Option<&str>; STATE_COUNT] = {
    let mut labels = [None; STATE_COUNT];
    labels[State::Busy.item_index() as usize] = Some("ocupada");
    labels[State::Marked.item_index() as usize] = Some("marcada");
    labels[State::Collapsed.item_index() as usize] = Some("contraída");
    labels[State::ExpandedState.item_index() as usize] = Some("expandida");
    labels[State::Minimized.item_index() as usize] = Some("minimizada");
    labels[State::Pressed.item_index() as usize] = Some("presionada");
    labels[State::Picked.item_index() as usize] = Some("seleccionada");
    labels[State::Indeterminate.item_index() as usize] = Some("parcialmente marcada");
    labels[State::Mandatory.item_index() as usize] = Some("obligatoria");
    labels[State::Truncated.item_index() as usize] = Some("truncada");
    labels[State::Defaulted.item_index() as usize] = Some("predeterminada");
    labels[State::Visited.item_index() as usize] = Some("visitada");
    labels
};

/// adapts the variable adjectives to the gender of the role; unknown roles use the base form.
#[must_use]
pub const fn text_state_for_role(current_status: State, role: Role) -> Option<&'static str> {
    let number = current_status.item_index() as usize;
    if role_is_feminine(role)
        && number < STATE_COUNT
        && let Some(label) = FEMININE_STATE_NAMES[number]
    {
        return Some(label);
    }
    text_state(current_status)
}

/// Roles with an explicit feminine gender in their Spanish name.
const FEMININE_ROLES: [Role; 48] = [
    Role::LabelOfShortcut,
    Role::Alert,
    Role::Animation,
    Role::Arrow,
    Role::AreaOfDrawing,
    Role::CheckboxOfVerification,
    Role::Pane,
    Role::View,
    Role::WindowInternal,
    Role::AccessibleImage,
    Role::Caption,
    Role::List,
    Role::BarOfMenus,
    Role::Tab,
    Role::ListOfTabs,
    Role::BarOfProgress,
    Role::BarOfDisplacement,
    Role::BarOfState,
    Role::Grid,
    Role::SpreadsheetCell,
    Role::BarOfTools,
    Role::WindowOfApplication,
    Role::ApplicationInstance,
    Role::BarOfEdition,
    Role::Page,
    Role::Section,
    Role::WindowOfMethodOfInput,
    Role::Row,
    Role::Spreadsheet,
    Role::Presentation,
    Role::TableInTree,
    Role::Notification,
    Role::BarOfInformation,
    Role::BarOfLevel,
    Role::BarOfTitle,
    Role::Quote,
    Role::Definition,
    Role::Legend,
    Role::Rule,
    Role::Marquee,
    Role::Mathematics,
    Role::Rating,
    Role::Fraction,
    Role::Root,
    Role::ListOfDescriptions,
    Role::Description,
    Role::NoteToTheFoot,
    Role::Suggestion,
];

/// Roles that at-spi defines today.
const ROLE_COUNT: usize = Role::Switch.number() as usize + 1;

/// Whether each role number is feminine.
const IS_FEMININE: [bool; ROLE_COUNT] = {
    let mut feminine = [false; ROLE_COUNT];
    let mut entry = 0;
    while entry < FEMININE_ROLES.len() {
        feminine[FEMININE_ROLES[entry].number() as usize] = true;
        entry += 1;
    }
    feminine
};

/// Whether the Spanish name of the role is feminine; an unknown role is not.
const fn role_is_feminine(role: Role) -> bool {
    let number = role.number() as usize;
    number < ROLE_COUNT && IS_FEMININE[number]
}

#[cfg(test)]
mod tests_missing {
    use super::{text_state_absent, text_state_absent_for_role};
    use domain::{Role, State};

    #[test]
    fn announces_unchecked_checkbox_and_insensitive_control() {
        assert_eq!(text_state_absent(State::Marked), Some("no marcado"));
        assert_eq!(text_state_absent(State::Sensitive), Some("no disponible"));
        assert_eq!(text_state_absent(State::ExpandedState), None);
        assert_eq!(text_state_absent(State::Focused), None);
    }

    #[test]
    fn selection_and_pressed_state_match_accessible_role() {
        assert_eq!(
            text_state_absent_for_role(State::Picked, Role::ElementOfList),
            Some("no seleccionado")
        );
        assert_eq!(
            text_state_absent_for_role(State::Picked, Role::Tab),
            Some("no seleccionada")
        );
        assert_eq!(
            text_state_absent_for_role(State::Pressed, Role::ButtonOfToggle),
            Some("no presionado")
        );
        assert_eq!(
            text_state_absent_for_role(State::Pressed, Role::AccessibleImage),
            Some("no presionada")
        );
    }

    #[test]
    fn unchecked_state_agrees_with_role_gender() {
        assert_eq!(
            text_state_absent_for_role(State::Marked, Role::CheckboxOfVerification),
            Some("no marcada")
        );
        assert_eq!(
            text_state_absent_for_role(State::Marked, Role::ButtonOfToggle),
            Some("no marcado")
        );
        assert_eq!(
            text_state_absent_for_role(State::Sensitive, Role::ControlButton),
            Some("no disponible")
        );
        assert_eq!(
            text_state_absent_for_role(State::Sensitive, Role::CheckboxOfVerification),
            Some("no disponible")
        );
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod test_suite {
    use super::text_state;
    use domain::State;

    const REFERENCE: &str = include_str!("../../../docs/referencia/04-atspi-enumeraciones.md");

    #[test]
    fn text_and_internal_states_match_local_reference() {
        let states = REFERENCE
            .split_once("## estados\n")
            .expect("sección estados de la referencia")
            .1
            .split_once("\n## relaciones")
            .expect("sección relaciones posterior a estados")
            .0;
        let mut quantity = 0;

        for text_line in states
            .lines()
            .filter(|text_line| text_line.starts_with("- "))
        {
            let (input_value, remainder) = text_line
                .trim_start_matches("- ")
                .split_once(": `")
                .expect("valor y nombre del estado en la referencia");
            let (object_name, spoken_text) = remainder
                .split_once("`: ")
                .expect("nombre y texto del estado en la referencia");
            let input_value = input_value
                .parse::<u32>()
                .expect("valor numérico de estado");
            let current_status =
                State::from_value(input_value).expect("estado definido en el dominio");
            let spoken_text = spoken_text
                .strip_suffix('.')
                .expect("punto final de la referencia");
            let anticipated = if spoken_text == "interno" {
                None
            } else {
                Some(spoken_text)
            };

            assert_eq!(
                text_state(current_status),
                anticipated,
                "{object_name} ({input_value})"
            );
            quantity += 1;
        }

        assert_eq!(quantity, 45, "incluye el alias ATSPI_STATE_DEFAULT");
    }
}
