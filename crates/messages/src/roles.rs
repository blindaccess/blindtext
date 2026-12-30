//! Spoken text for accessible roles.

use crate::language::SessionLanguage;
use domain::Role;

const ROLE_COUNT: usize = Role::Switch.number() as usize + 1;
const UNKNOWN_ROLE: (&str, &str) = ("desconocido", "unknown");

// The role values are the AT-SPI indices.
const ROLE_NAMES: [(&str, &str); ROLE_COUNT] = {
    let mut labels = [UNKNOWN_ROLE; ROLE_COUNT];
    labels[Role::Invalid.number() as usize] = ("inválido", "invalid");
    labels[Role::LabelOfShortcut.number() as usize] = ("etiqueta de atajo", "accelerator label");
    labels[Role::Alert.number() as usize] = ("alerta", "alert");
    labels[Role::Animation.number() as usize] = ("animación", "animation");
    labels[Role::Arrow.number() as usize] = ("flecha", "arrow");
    labels[Role::Calendar.number() as usize] = ("calendario", "calendar");
    labels[Role::Canvas.number() as usize] = ("lienzo", "canvas");
    labels[Role::CheckboxOfVerification.number() as usize] =
        ("casilla de verificación", "checkbox");
    labels[Role::ElementOfMenuWithCheckbox.number() as usize] =
        ("elemento de menú con casilla", "check menu item");
    labels[Role::ColorSelector.number() as usize] = ("selector de color", "color chooser");
    labels[Role::HeaderOfColumn.number() as usize] = ("encabezado de columna", "column header");
    labels[Role::HeaderOfColumnOfTable.number() as usize] =
        ("encabezado de columna", "column header");
    labels[Role::FrameCombined.number() as usize] = ("cuadro combinado", "combo box");
    labels[Role::EditorOfDate.number() as usize] = ("editor de fecha", "date editor");
    labels[Role::IconOfDesktop.number() as usize] = ("icono de escritorio", "desktop icon");
    labels[Role::Desktop.number() as usize] = ("escritorio", "desktop");
    labels[Role::Dial.number() as usize] = ("dial", "dial");
    labels[Role::Dialog.number() as usize] = ("diálogo", "dialog");
    labels[Role::PanelOfFolders.number() as usize] = ("panel de carpetas", "directory pane");
    labels[Role::AreaOfDrawing.number() as usize] = ("área de dibujo", "drawing area");
    labels[Role::SelectorOfFiles.number() as usize] = ("selector de archivos", "file chooser");
    labels[Role::Padding.number() as usize] = ("relleno", "filler");
    labels[Role::TraversableWithFocus.number() as usize] = ("recorrible con foco", "focusable");
    labels[Role::SelectorOfSource.number() as usize] = ("selector de fuente", "font chooser");
    labels[Role::Pane.number() as usize] = ("ventana", "window");
    labels[Role::WindowOfApplication.number() as usize] = ("ventana", "window");
    labels[Role::PanelOfGlass.number() as usize] = ("panel de vidrio", "glass pane");
    labels[Role::ContainerHtml.number() as usize] = ("contenedor html", "HTML container");
    labels[Role::Icon.number() as usize] = ("icono", "icon");
    labels[Role::AccessibleImage.number() as usize] = ("imagen", "image");
    labels[Role::WindowInternal.number() as usize] = ("ventana interna", "internal frame");
    labels[Role::Caption.number() as usize] = ("etiqueta", "label");
    labels[Role::PanelInLayers.number() as usize] = ("panel en capas", "layered pane");
    labels[Role::List.number() as usize] = ("lista", "list");
    labels[Role::ElementOfList.number() as usize] = ("elemento de lista", "list item");
    labels[Role::Menu.number() as usize] = ("menú", "menu");
    labels[Role::BarOfMenus.number() as usize] = ("barra de menús", "menu bar");
    labels[Role::ElementOfMenu.number() as usize] = ("elemento de menú", "menu item");
    labels[Role::PanelOfOptions.number() as usize] = ("panel de opciones", "option pane");
    labels[Role::Tab.number() as usize] = ("pestaña", "tab");
    labels[Role::ListOfTabs.number() as usize] = ("lista de pestañas", "tab list");
    labels[Role::Panel.number() as usize] = ("panel", "panel");
    labels[Role::FieldOfPassword.number() as usize] = ("campo de contraseña", "password field");
    labels[Role::MenuPopup.number() as usize] = ("menú emergente", "popup menu");
    labels[Role::BarOfProgress.number() as usize] = ("barra de progreso", "progress bar");
    labels[Role::ControlButton.number() as usize] = ("botón", "button");
    labels[Role::ButtonOfOption.number() as usize] = ("botón de opción", "radio button");
    labels[Role::ElementOfMenuOfOption.number() as usize] =
        ("elemento de menú de opción", "radio menu item");
    labels[Role::PanelRoot.number() as usize] = ("panel raíz", "root pane");
    labels[Role::HeaderOfRow.number() as usize] = ("encabezado de fila", "row header");
    labels[Role::HeaderOfRowOfTable.number() as usize] = ("encabezado de fila", "row header");
    labels[Role::BarOfDisplacement.number() as usize] = ("barra de desplazamiento", "scroll bar");
    labels[Role::PanelWithDisplacement.number() as usize] =
        ("panel con desplazamiento", "scroll pane");
    labels[Role::Separator.number() as usize] = ("separador", "separator");
    labels[Role::ControlSlider.number() as usize] = ("control deslizante", "slider");
    labels[Role::FieldNumeric.number() as usize] = ("campo numérico", "spin button");
    labels[Role::PanelDivided.number() as usize] = ("panel dividido", "split pane");
    labels[Role::BarOfState.number() as usize] = ("barra de estado", "status bar");
    labels[Role::Grid.number() as usize] = ("tabla", "table");
    labels[Role::SpreadsheetCell.number() as usize] = ("celda", "cell");
    labels[Role::ElementOfMenuDetachable.number() as usize] =
        ("elemento de menú desprendible", "tear-off menu item");
    labels[Role::Terminal.number() as usize] = ("terminal", "terminal");
    labels[Role::TextContent.number() as usize] = ("texto", "text");
    labels[Role::ButtonOfToggle.number() as usize] = ("botón de alternancia", "toggle button");
    labels[Role::BarOfTools.number() as usize] = ("barra de herramientas", "tool bar");
    labels[Role::MessagePopup.number() as usize] = ("mensaje emergente", "tool tip");
    labels[Role::Tree.number() as usize] = ("árbol", "tree");
    labels[Role::TableInTree.number() as usize] = ("tabla en árbol", "tree table");
    labels[Role::Unknown.number() as usize] = ("desconocido", "unknown");
    labels[Role::View.number() as usize] = ("vista", "viewport");
    labels[Role::Expanded.number() as usize] = ("extendido", "extended");
    labels[Role::Header.number() as usize] = ("encabezado", "header");
    labels[Role::Foot.number() as usize] = ("pie", "footer");
    labels[Role::Paragraph.number() as usize] = ("párrafo", "paragraph");
    labels[Role::Rule.number() as usize] = ("regla", "ruler");
    labels[Role::ApplicationInstance.number() as usize] = ("aplicación", "application");
    labels[Role::Autocomplete.number() as usize] = ("autocompletado", "autocomplete");
    labels[Role::BarOfEdition.number() as usize] = ("barra de edición", "edit bar");
    labels[Role::ObjectEmbedded.number() as usize] = ("objeto incrustado", "embedded object");
    labels[Role::FieldOfText.number() as usize] = ("campo de texto", "text field");
    labels[Role::Graphic.number() as usize] = ("gráfico", "chart");
    labels[Role::Legend.number() as usize] = ("leyenda", "caption");
    labels[Role::DocumentText.number() as usize] = ("documento", "document");
    labels[Role::Title.number() as usize] = ("título", "heading");
    labels[Role::Page.number() as usize] = ("página", "page");
    labels[Role::Section.number() as usize] = ("sección", "section");
    labels[Role::ObjectRedundant.number() as usize] = ("objeto redundante", "redundant object");
    labels[Role::InputForm.number() as usize] = ("formulario", "form");
    labels[Role::Link.number() as usize] = ("enlace", "link");
    labels[Role::WindowOfMethodOfInput.number() as usize] =
        ("ventana de método de entrada", "input method window");
    labels[Role::Row.number() as usize] = ("fila", "row");
    labels[Role::ElementOfTree.number() as usize] = ("elemento de árbol", "tree item");
    labels[Role::Spreadsheet.number() as usize] = ("hoja de cálculo", "spreadsheet");
    labels[Role::Presentation.number() as usize] = ("presentación", "presentation");
    labels[Role::DocumentOfText.number() as usize] = ("documento de texto", "text document");
    labels[Role::DocumentWeb.number() as usize] = ("documento web", "web document");
    labels[Role::Mail.number() as usize] = ("correo", "email");
    labels[Role::Comment.number() as usize] = ("comentario", "comment");
    labels[Role::FrameOfList.number() as usize] = ("cuadro de lista", "list box");
    labels[Role::ObjectGroup.number() as usize] = ("grupo", "group");
    labels[Role::MapOfImage.number() as usize] = ("mapa de imagen", "image map");
    labels[Role::Notification.number() as usize] = ("notificación", "notification");
    labels[Role::BarOfInformation.number() as usize] = ("barra de información", "info bar");
    labels[Role::BarOfLevel.number() as usize] = ("barra de nivel", "level bar");
    labels[Role::BarOfTitle.number() as usize] = ("barra de título", "title bar");
    labels[Role::Quote.number() as usize] = ("cita", "blockquote");
    labels[Role::Audio.number() as usize] = ("audio", "audio");
    labels[Role::Video.number() as usize] = ("video", "video");
    labels[Role::Definition.number() as usize] = ("definición", "definition");
    labels[Role::Article.number() as usize] = ("artículo", "article");
    labels[Role::PointOfReference.number() as usize] = ("punto de referencia", "landmark");
    labels[Role::Record.number() as usize] = ("registro", "log");
    labels[Role::Marquee.number() as usize] = ("marquesina", "marquee");
    labels[Role::Mathematics.number() as usize] = ("matemática", "math");
    labels[Role::Rating.number() as usize] = ("calificación", "rating");
    labels[Role::Timer.number() as usize] = ("temporizador", "timer");
    labels[Role::TextStatic.number() as usize] = ("texto estático", "static text");
    labels[Role::Fraction.number() as usize] = ("fracción", "fraction");
    labels[Role::Root.number() as usize] = ("raíz", "root");
    labels[Role::Subscript.number() as usize] = ("subíndice", "subscript");
    labels[Role::Superscript.number() as usize] = ("superíndice", "superscript");
    labels[Role::ListOfDescriptions.number() as usize] =
        ("lista de descripciones", "description list");
    labels[Role::WordForm.number() as usize] = ("término", "term");
    labels[Role::Description.number() as usize] = ("descripción", "description");
    labels[Role::NoteToTheFoot.number() as usize] = ("nota al pie", "footnote");
    labels[Role::TextDeleted.number() as usize] = ("texto eliminado", "deleted text");
    labels[Role::TextInserted.number() as usize] = ("texto insertado", "inserted text");
    labels[Role::Highlighted.number() as usize] = ("resaltado", "highlight");
    labels[Role::Suggestion.number() as usize] = ("sugerencia", "suggestion");
    labels[Role::ButtonWithMenu.number() as usize] = ("botón con menú", "menu button");
    labels[Role::Switch.number() as usize] = ("interruptor", "switch");
    labels
};

/// Returns the Spanish name of an accessible role.
#[must_use]
pub const fn text_role(role: Role) -> &'static str {
    role_text(SessionLanguage::Spanish, role)
}

pub(crate) const fn role_text(language: SessionLanguage, role: Role) -> &'static str {
    let index = role.number() as usize;
    let (spanish, english) = if index < ROLE_COUNT && !matches!(role, Role::NoRecognized(_)) {
        ROLE_NAMES[index]
    } else {
        UNKNOWN_ROLE
    };
    language.text(spanish, english)
}

#[cfg(test)]
mod test_suite {
    use super::text_role;
    use domain::Role;

    #[test]
    fn text_matches_entire_reference_role_section() {
        let reference = include_str!("../../../docs/referencia/04-atspi-enumeraciones.md");
        let mut quantity = 0;

        for text_line in reference.lines() {
            let Some(contents_value) = text_line.strip_prefix("- ") else {
                continue;
            };
            let Some((input_value, remainder)) = contents_value.split_once(": `ATSPI_ROLE_") else {
                continue;
            };
            let Some((_, spoken_text)) = remainder.split_once("`: ") else {
                continue;
            };
            let Ok(input_value) = input_value.parse::<u32>() else {
                continue;
            };
            let spoken_text = spoken_text.strip_suffix('.').unwrap_or(spoken_text);

            assert_eq!(
                text_role(Role::from_value(input_value)),
                spoken_text,
                "rol {input_value}"
            );
            quantity += 1;
        }

        assert_eq!(quantity, 132);
    }

    #[test]
    fn preserves_useful_text_for_unknown_roles() {
        assert_eq!(text_role(Role::NoRecognized(131)), "desconocido");
    }
}
