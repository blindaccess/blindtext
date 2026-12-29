//! Short descriptions of actions available in keyboard learning mode.
use crate::language::SessionLanguage;
use core::fmt::{self, Write};
use domain::{
    HeadingLevel, LiveRegionNavigation, NavigationDirection, ReaderCommand, StructuralElement,
};
pub const START_MODE_LEARNING: &str = "Modo aprendizaje. Pulse una tecla para conocer la función solicitada. Pulse Escape para salir.";
pub const END_MODE_LEARNING: &str = "Fin del modo aprendizaje.";
pub const COMMAND_WITHOUT_ASSIGN: &str = "Sin comando asignado.";

const START_ENGLISH: &str = "Learn mode. Press a key to learn what it does. Press Escape to exit.";
const END_ENGLISH: &str = "End of learn mode.";
const UNASSIGNED_ENGLISH: &str = "No command assigned.";

/// Announces a learning-mode transition or an unassigned key.
pub enum LearningMessage {
    Started,
    Ended,
    Unassigned,
}

impl LearningMessage {
    /// Returns the message in the requested language.
    #[must_use]
    pub const fn text(self, language: SessionLanguage) -> &'static str {
        match self {
            Self::Started => language.text(START_MODE_LEARNING, START_ENGLISH),
            Self::Ended => language.text(END_MODE_LEARNING, END_ENGLISH),
            Self::Unassigned => language.text(COMMAND_WITHOUT_ASSIGN, UNASSIGNED_ENGLISH),
        }
    }
}

/// Confirm that the compositor released the reader shortcuts.
#[must_use]
pub const fn pass_next_key(language: SessionLanguage) -> &'static str {
    language.text(
        "La próxima tecla va a la aplicación.",
        "The next key goes to the application.",
    )
}

/// Announce a notification whose words did not come.
#[must_use]
pub const fn notification_unread(language: SessionLanguage) -> &'static str {
    language.text(
        "Hay una notificación que no pude leer.",
        "There is a notification that could not be read.",
    )
}

/// Announce whether the current application sleeps.
#[must_use]
pub const fn sleep_mode(language: SessionLanguage, sleeping: bool) -> &'static str {
    if sleeping {
        language.text("Aplicación dormida.", "Application asleep.")
    } else {
        language.text("Aplicación despierta.", "Application awake.")
    }
}

mod command_catalog;
pub use command_catalog::write_help_command_in;

/// Writes the command description in Spanish.
///
/// # Errors
///
/// Returns the destination's formatting error.
pub fn write_help_command(command: ReaderCommand, output: &mut impl Write) -> fmt::Result {
    write_help_command_in(SessionLanguage::Spanish, command, output)
}

// Structural directions precede the element in English and follow it in Spanish.
fn write_navigation_structural(
    language: SessionLanguage,
    element: StructuralElement,
    direction: NavigationDirection,
    output: &mut impl Write,
) -> fmt::Result {
    let (singular, _) = forms_element(language, element);
    let direction = direction_word(language, direction);
    match language {
        SessionLanguage::Spanish => write!(output, "ir {singular} {direction}"),
        SessionLanguage::English => write!(output, "go to the {direction} {singular}"),
    }
}

fn write_element_list(
    language: SessionLanguage,
    element: StructuralElement,
    output: &mut impl Write,
) -> fmt::Result {
    let (_, plural) = forms_element(language, element);
    output.write_str(language.text("mostrar la lista de ", "show the list of "))?;
    output.write_str(plural)
}

fn write_separator(
    language: SessionLanguage,
    direction: NavigationDirection,
    output: &mut impl Write,
) -> fmt::Result {
    output.write_str(match direction {
        NavigationDirection::Previous => {
            language.text("ir al separador anterior", "go to the previous separator")
        }
        NavigationDirection::Next => {
            language.text("ir al separador siguiente", "go to the next separator")
        }
    })
}

fn write_movement(
    language: SessionLanguage,
    movement: LiveRegionNavigation,
    output: &mut impl Write,
) -> fmt::Result {
    output.write_str(match movement {
        LiveRegionNavigation::Previous => language.text(
            "leer el mensaje anterior de una región viva",
            "read the previous message in a live region",
        ),
        LiveRegionNavigation::Next => language.text(
            "leer el mensaje siguiente de una región viva",
            "read the next message in a live region",
        ),
        LiveRegionNavigation::Last => language.text(
            "leer el último mensaje de una región viva",
            "read the latest message in a live region",
        ),
    })
}

fn write_navigation_title(
    language: SessionLanguage,
    level: HeadingLevel,
    direction: NavigationDirection,
    output: &mut impl Write,
) -> fmt::Result {
    let direction = direction_word(language, direction);
    let level = level_word(language, level);
    match language {
        SessionLanguage::Spanish => write!(output, "ir al título de nivel {level} {direction}"),
        SessionLanguage::English => write!(output, "go to the {direction} level {level} heading"),
    }
}

fn write_heading_list(
    language: SessionLanguage,
    level: HeadingLevel,
    output: &mut impl Write,
) -> fmt::Result {
    output.write_str(language.text(
        "mostrar la lista de títulos de nivel ",
        "show the list of headings at level ",
    ))?;
    output.write_str(level_word(language, level))
}

const fn direction_word(language: SessionLanguage, direction: NavigationDirection) -> &'static str {
    match direction {
        NavigationDirection::Previous => language.text("anterior", "previous"),
        NavigationDirection::Next => language.text("siguiente", "next"),
    }
}

const fn level_word(language: SessionLanguage, level: HeadingLevel) -> &'static str {
    match level {
        HeadingLevel::One => language.text("uno", "one"),
        HeadingLevel::Two => language.text("dos", "two"),
        HeadingLevel::Three => language.text("tres", "three"),
        HeadingLevel::Four => language.text("cuatro", "four"),
        HeadingLevel::Five => language.text("cinco", "five"),
        HeadingLevel::Six => language.text("seis", "six"),
    }
}

// The Spanish singular includes its preposition and article.
macro_rules! catalog_elements {
    ($($variant:ident => (($singular_es:literal, $plural_es:literal),
                          ($singular_en:literal, $plural_en:literal)),)*) => {
        const fn forms_element(
            language: SessionLanguage,
            element: StructuralElement,
        ) -> (&'static str, &'static str) {
            match element {
                $(StructuralElement::$variant => (
                    language.text($singular_es, $singular_en),
                    language.text($plural_es, $plural_en),
                ),)*
            }
        }
    };
}

catalog_elements! {
    Quote => (("a la cita", "citas"), ("quote", "quotes")),
    ControlButton => (("al botón", "botones"), ("button", "buttons")),
    CheckboxOfVerification => (("a la casilla de verificación", "casillas de verificación"), ("checkbox", "checkboxes")),
    FrameCombined => (("al cuadro combinado", "cuadros combinados"), ("combo box", "combo boxes")),
    FieldOfText => (("al campo de texto", "campos de texto"), ("text field", "text fields")),
    FieldOfForm => (("al campo de formulario", "campos de formulario"), ("form field", "form fields")),
    Title => (("al título", "títulos"), ("heading", "headings")),
    AccessibleImage => (("a la imagen", "imágenes"), ("image", "images")),
    PointOfReference => (("al punto de referencia", "puntos de referencia"), ("landmark", "landmarks")),
    List => (("a la lista", "listas"), ("list", "lists")),
    ElementOfList => (("al elemento de lista", "elementos de lista"), ("list item", "list items")),
    Paragraph => (("al párrafo", "párrafos"), ("paragraph", "paragraphs")),
    ButtonOfOption => (("al botón de opción", "botones de opción"), ("radio button", "radio buttons")),
    Grid => (("a la tabla", "tablas"), ("table", "tables")),
    Link => (("al enlace", "enlaces"), ("link", "links")),
    LinkNoVisited => (("al enlace no visitado", "enlaces no visitados"), ("unvisited link", "unvisited links")),
    LinkVisited => (("al enlace visitado", "enlaces visitados"), ("visited link", "visited links")),
    ObjectLarge => (("al objeto grande", "objetos grandes"), ("large object", "large objects")),
    ClickableElement => (("al elemento en el que se puede hacer clic", "elementos en los que se puede hacer clic"), ("clickable item", "clickable items")),
    FrameInternal => (("al marco interno", "marcos internos"), ("frame", "frames")),
    Annotation => (("a la anotación", "anotaciones"), ("annotation", "annotations")),
    Equation => (("a la fórmula", "fórmulas"), ("math formula", "math formulas")),
}
#[cfg(test)]
mod test_suite {
    #![allow(clippy::unwrap_used)] // A failure of the setup has to fail the test.
    use super::*;
    #[test]
    fn describes_representative_actions_and_parameters() {
        let cases = [
            (ReaderCommand::GoTOTheWordNext, "ir a la palabra siguiente"),
            (ReaderCommand::SilenceTheSpeech, "silenciar la voz"),
            (
                ReaderCommand::NavigateSeparator(NavigationDirection::Previous),
                "ir al separador anterior",
            ),
            (
                ReaderCommand::NavigateElementStructural {
                    element: StructuralElement::Title,
                    direction_value: NavigationDirection::Next,
                },
                "ir al título siguiente",
            ),
            (
                ReaderCommand::NavigateElementStructural {
                    element: StructuralElement::Quote,
                    direction_value: NavigationDirection::Previous,
                },
                "ir a la cita anterior",
            ),
            (
                ReaderCommand::ShowListOfTitlesPerLevel(HeadingLevel::Four),
                "mostrar la lista de títulos de nivel cuatro",
            ),
        ];
        for (reader_command, anticipated) in cases {
            let mut spoken_text = String::new();
            write_help_command(reader_command, &mut spoken_text).unwrap();
            assert_eq!(spoken_text, anticipated);
        }
    }
    #[test]
    fn english_descriptions_cover_simple_and_compound_commands() {
        let cases = [
            (ReaderCommand::SilenceTheSpeech, "silence speech"),
            (
                ReaderCommand::NavigateSeparator(NavigationDirection::Previous),
                "go to the previous separator",
            ),
            (
                ReaderCommand::NavigateTitlePerLevel {
                    tier: HeadingLevel::Two,
                    direction_value: NavigationDirection::Next,
                },
                "go to the next level two heading",
            ),
            (
                ReaderCommand::ShowListStructural(StructuralElement::ControlButton),
                "show the list of buttons",
            ),
            (
                ReaderCommand::ShowListOfTitlesPerLevel(HeadingLevel::Four),
                "show the list of headings at level four",
            ),
            (
                ReaderCommand::MovePerRegionsLive(LiveRegionNavigation::Last),
                "read the latest message in a live region",
            ),
        ];
        for (command, expected) in cases {
            let mut output = String::new();
            write_help_command_in(SessionLanguage::English, command, &mut output).unwrap();
            assert_eq!(output, expected);
        }
    }

    #[test]
    fn mode_messages_are_distinguishable() {
        assert_ne!(START_MODE_LEARNING, END_MODE_LEARNING);
        assert_ne!(END_MODE_LEARNING, COMMAND_WITHOUT_ASSIGN);
        assert!(START_MODE_LEARNING.contains("Escape"));
    }
    #[test]
    fn propagates_destination_error() {
        struct DestinationFailed;
        impl Write for DestinationFailed {
            fn write_str(&mut self, _: &str) -> fmt::Result {
                Err(fmt::Error)
            }
        }
        assert!(write_help_command(ReaderCommand::ExitOfReader, &mut DestinationFailed).is_err());
    }
}
