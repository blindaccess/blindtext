//! The actions of the focused object, read on request (f20.026).

use std::fmt::{self, Write};

use crate::language::SessionLanguage;

/// Says the actions separated by commas, or that the object has none.
///
/// # Errors
/// Propagates the buffer write error.
pub fn write_actions(
    destination: &mut impl Write,
    actions: Option<&str>,
    is_partial: bool,
    language: SessionLanguage,
) -> fmt::Result {
    match actions.map(str::trim).filter(|actions| !actions.is_empty()) {
        Some(actions) => {
            destination.write_str(language.text("Acciones: ", "Actions: "))?;
            destination.write_str(actions)?;
            if is_partial {
                destination.write_str(language.text(
                    ". Hay otras que no pude leer.",
                    ". Others could not be read.",
                ))?;
            }
            Ok(())
        }
        None => destination.write_str(language.text("Sin acciones", "No actions")),
    }
}

/// States that require an announcement when exploring the actions.
#[derive(Clone, Copy)]
pub enum ActionNotice {
    OpenList,
    Failed,
    /// The object offers other actions now, so none was performed.
    Changed,
    /// The action before has not ended.
    Busy,
}

/// Writes the error or the shortcut to open the list.
///
/// # Errors
/// The destination did not accept the text.
pub fn write_action_notice(
    destination: &mut impl Write,
    notice: ActionNotice,
    language: SessionLanguage,
) -> fmt::Result {
    let text = match notice {
        ActionNotice::OpenList => language.text(
            "Abrí las acciones con la tecla del lector y O.",
            "Open the actions with the reader key and O.",
        ),
        ActionNotice::Failed => language.text(
            "No se pudo ejecutar la acción.",
            "The action could not be performed.",
        ),
        ActionNotice::Changed => language.text(
            "Las acciones cambiaron. Elegí otra vez.",
            "The actions have changed. Choose again.",
        ),
        ActionNotice::Busy => language.text(
            "La acción anterior no terminó.",
            "The action before has not ended.",
        ),
    };
    destination.write_str(text)
}

/// Writes the name and position of the chosen action.
///
/// # Errors
/// The destination did not accept the text.
pub fn write_selected_action(
    destination: &mut impl Write,
    name: &str,
    position: usize,
    count: usize,
    language: SessionLanguage,
) -> fmt::Result {
    let label = language.text("Acción", "Action");
    let of = language.text("de", "of");
    write!(destination, "{label} {position} {of} {count}: {name}")
}

#[cfg(test)]
mod test_suite {
    use super::write_actions;
    use crate::language::SessionLanguage::{English, Spanish};

    #[test]
    fn says_the_actions_or_their_absence() {
        let mut spoken_text = String::new();
        write_actions(&mut spoken_text, Some("pulsar, activar"), false, Spanish).expect("escritor");
        assert_eq!(spoken_text, "Acciones: pulsar, activar");
        spoken_text.clear();
        write_actions(&mut spoken_text, Some(" "), false, English).expect("escritor");
        assert_eq!(spoken_text, "No actions");
    }
}
