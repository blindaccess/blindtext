//! Braille line of the focus: name, role and states with brief indicators. It receives the same
//! data as speech (`sort_presentation`) and writes into the caller's buffer, without reserving
//! memory.

use crate::{text_data, text_data_for_role, text_role_braille};
use core::fmt::{self, Write};
use domain::{BrailleRoleStyle, PresentationData, Role, State};

/// Writes the braille line of the focus into `destination`.
///
/// # Errors
///
/// Returns the error of the `destination` buffer if it cannot receive the text.
///
/// Ancestors are not written, same as in speech. Checked checkbox `<x>`, unchecked `< >`, partial
/// `<->`; radio button `(x)` or `( )` at the end of the line; pressed toggle button `=`; expanded
/// `-`; collapsed `+`. Other states use their spoken text.
pub fn write_line_braille<'a>(
    project_data: impl IntoIterator<Item = PresentationData<'a>>,
    style: BrailleRoleStyle,
    destination: &mut impl Write,
) -> fmt::Result {
    let mut text_line = Line {
        destination,
        style,
        role: None,
        first_entry: true,
        indeterminate: false,
        tagged: false,
    };
    for data_record in project_data {
        text_line.data_record(data_record)?;
    }
    text_line.closes()
}

/// State of a line's writing: which role it is, and whether a partial or checked state was already
/// seen.
struct Line<'d, W: Write> {
    destination: &'d mut W,
    style: BrailleRoleStyle,
    role: Option<Role>,
    first_entry: bool,
    indeterminate: bool,
    tagged: bool,
}

impl<W: Write> Line<'_, W> {
    fn data_record(&mut self, data_record: PresentationData<'_>) -> fmt::Result {
        match data_record {
            PresentationData::Ancestor(_) => Ok(()),
            PresentationData::Role(role) => {
                self.role = Some(role);
                self.token(text_role_braille(role, self.style))
            }
            PresentationData::State(current_status) => self.current_status(current_status),
            PresentationData::StateAbsent(current_status) => self.state_absent(current_status),
            PresentationData::Name(_)
            | PresentationData::Description(_)
            | PresentationData::Position(_) => self.text_with_role(data_record),
        }
    }

    fn current_status(&mut self, current_status: State) -> fmt::Result {
        match (self.role, current_status) {
            (
                Some(Role::CheckboxOfVerification | Role::ElementOfMenuWithCheckbox),
                State::Marked,
            ) => self.token("<x>"),
            (
                Some(Role::CheckboxOfVerification | Role::ElementOfMenuWithCheckbox),
                State::Indeterminate,
            ) => {
                self.indeterminate = true;
                self.token("<->")
            }
            // both states are one mark
            (Some(Role::ButtonOfToggle), State::Marked | State::Pressed) => {
                if std::mem::replace(&mut self.tagged, true) {
                    return Ok(());
                }
                self.token("=")
            }
            (Some(Role::ButtonOfOption), State::Marked) => {
                self.tagged = true;
                Ok(())
            }
            (_, State::ExpandedState) => self.token("-"),
            (_, State::Collapsed) => self.token("+"),
            _ => self.text_with_role(PresentationData::State(current_status)),
        }
    }

    fn state_absent(&mut self, current_status: State) -> fmt::Result {
        match (self.role, current_status) {
            (
                Some(Role::CheckboxOfVerification | Role::ElementOfMenuWithCheckbox),
                State::Marked,
            ) => {
                if self.indeterminate {
                    Ok(())
                } else {
                    self.token("< >")
                }
            }
            _ => self.text_with_role(PresentationData::StateAbsent(current_status)),
        }
    }

    /// At the end of the line, the radio button shows whether it is selected.
    fn closes(&mut self) -> fmt::Result {
        match self.role {
            Some(Role::ButtonOfOption) => self.token(if self.tagged { "(x)" } else { "( )" }),
            _ => Ok(()),
        }
    }

    fn text_with_role(&mut self, data_record: PresentationData<'_>) -> fmt::Result {
        let spoken_text = match self.role {
            Some(role) => text_data_for_role(data_record, role),
            None => text_data(data_record),
        };
        match spoken_text {
            Some(spoken_text) => self.token(spoken_text),
            None => Ok(()),
        }
    }

    fn token(&mut self, spoken_text: impl fmt::Display) -> fmt::Result {
        if !self.first_entry {
            self.destination.write_char(' ')?;
        }
        self.first_entry = false;
        write!(self.destination, "{spoken_text}")
    }
}

#[cfg(test)]
mod test_suite {
    use super::write_line_braille;
    use domain::{BrailleRoleStyle, PresentationData, Role, State};

    fn text_line(project_data: &[PresentationData<'_>], style: BrailleRoleStyle) -> String {
        let mut output_result = String::new();
        write_line_braille(project_data.iter().copied(), style, &mut output_result)
            .expect("escribir en String no falla");
        output_result
    }

    #[test]
    fn announces_checked_and_unchecked_checkbox() {
        let flagged = [
            PresentationData::Name("acepto"),
            PresentationData::Role(Role::CheckboxOfVerification),
            PresentationData::State(State::Marked),
        ];
        let without_mark = [
            PresentationData::Name("acepto"),
            PresentationData::Role(Role::CheckboxOfVerification),
            PresentationData::StateAbsent(State::Marked),
        ];
        assert_eq!(
            text_line(&flagged, BrailleRoleStyle::Long),
            "acepto casilla de verificación <x>"
        );
        assert_eq!(
            text_line(&without_mark, BrailleRoleStyle::Long),
            "acepto casilla de verificación < >"
        );
        assert_eq!(
            text_line(&without_mark, BrailleRoleStyle::Short),
            "acepto cas < >"
        );
    }

    #[test]
    fn partially_checked_state_does_not_repeat_unchecked() {
        let partial = [
            PresentationData::Name("todas"),
            PresentationData::Role(Role::CheckboxOfVerification),
            PresentationData::State(State::Indeterminate),
            PresentationData::StateAbsent(State::Marked),
        ];
        assert_eq!(
            text_line(&partial, BrailleRoleStyle::Long),
            "todas casilla de verificación <->"
        );
    }

    #[test]
    fn announces_selected_and_unselected_radio_button() {
        let selected = [
            PresentationData::Name("sí"),
            PresentationData::Role(Role::ButtonOfOption),
            PresentationData::State(State::Marked),
        ];
        let no = [
            PresentationData::Name("no"),
            PresentationData::Role(Role::ButtonOfOption),
        ];
        assert_eq!(
            text_line(&selected, BrailleRoleStyle::Long),
            "sí botón de opción (x)"
        );
        assert_eq!(
            text_line(&no, BrailleRoleStyle::Long),
            "no botón de opción ( )"
        );
    }

    #[test]
    fn announces_pressed_toggle_button() {
        let pressed = [
            PresentationData::Name("negrita"),
            PresentationData::Role(Role::ButtonOfToggle),
            PresentationData::State(State::Pressed),
        ];
        assert_eq!(
            text_line(&pressed, BrailleRoleStyle::Long),
            "negrita botón de alternancia ="
        );
    }

    #[test]
    fn a_toggle_button_has_one_mark() {
        let both = [
            PresentationData::Name("negrita"),
            PresentationData::Role(Role::ButtonOfToggle),
            PresentationData::State(State::Marked),
            PresentationData::State(State::Pressed),
        ];
        assert_eq!(
            text_line(&both, BrailleRoleStyle::Long),
            "negrita botón de alternancia ="
        );
    }

    #[test]
    fn expanded_and_collapsed_tree_items() {
        let enlarged = [
            PresentationData::Name("carpeta"),
            PresentationData::Role(Role::ElementOfTree),
            PresentationData::State(State::ExpandedState),
        ];
        let collapsed = [
            PresentationData::Name("carpeta"),
            PresentationData::Role(Role::ElementOfTree),
            PresentationData::State(State::Collapsed),
        ];
        assert_eq!(
            text_line(&enlarged, BrailleRoleStyle::Long),
            "carpeta elemento de árbol -"
        );
        assert_eq!(
            text_line(&collapsed, BrailleRoleStyle::Long),
            "carpeta elemento de árbol +"
        );
    }

    #[test]
    fn role_without_states_announces_only_name_and_role() {
        let project_data = [
            PresentationData::Name("panel principal"),
            PresentationData::Role(Role::Panel),
        ];
        assert_eq!(
            text_line(&project_data, BrailleRoleStyle::Long),
            "panel principal panel"
        );
        assert_eq!(
            text_line(&project_data, BrailleRoleStyle::Short),
            "panel principal pane"
        );
    }

    #[test]
    fn other_states_use_their_spoken_text() {
        let project_data = [
            PresentationData::Name("lista"),
            PresentationData::Role(Role::List),
            PresentationData::State(State::SelectionMultiple),
        ];
        assert_eq!(
            text_line(&project_data, BrailleRoleStyle::Long),
            "lista lista selección múltiple"
        );
    }
}
