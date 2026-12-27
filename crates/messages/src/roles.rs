//! Spoken text for accessible roles.

use crate::language::SessionLanguage;
use domain::Role;

const ROLE_COUNT: usize = Role::Switch.input_value() as usize + 1;
const UNKNOWN_ROLE: (&str, &str) = ("desconocido", "unknown");

// The role values are the AT-SPI indices.
const ROLE_NAMES: [(&str, &str); ROLE_COUNT] = {
    let mut labels = [UNKNOWN_ROLE; ROLE_COUNT];
    labels[Role::Invalid.input_value() as usize] = ("inválido", "invalid");
    labels[Role::LabelOfShortcut.input_value() as usize] =
        ("etiqueta de atajo", "accelerator label");
    labels[Role::Alert.input_value() as usize] = ("alerta", "alert");
    labels[Role::Animation.input_value() as usize] = ("animación", "animation");
    labels[Role::Arrow.input_value() as usize] = ("flecha", "arrow");
    labels[Role::Calendar.input_value() as usize] = ("calendario", "calendar");
    labels[Role::Canvas.input_value() as usize] = ("lienzo", "canvas");
    labels[Role::CheckboxOfVerification.input_value() as usize] =
        ("casilla de verificación", "checkbox");
    labels[Role::ElementOfMenuWithCheckbox.input_value() as usize] =
        ("elemento de menú con casilla", "check menu item");
    labels[Role::SelectorDeColor.input_value() as usize] = ("selector de color", "color chooser");
    labels[Role::HeaderOfColumn.input_value() as usize] =
        ("encabezado de columna", "column header");
    labels[Role::HeaderOfColumnOfTable.input_value() as usize] =
        ("encabezado de columna", "column header");
    labels[Role::FrameCombined.input_value() as usize] = ("cuadro combinado", "combo box");
    labels[Role::EditorOfDate.input_value() as usize] = ("editor de fecha", "date editor");
    labels[Role::IconOfDesktop.input_value() as usize] = ("icono de escritorio", "desktop icon");
    labels[Role::Desktop.input_value() as usize] = ("escritorio", "desktop");
    labels[Role::Dial.input_value() as usize] = ("dial", "dial");
    labels[Role::Dialog.input_value() as usize] = ("diálogo", "dialog");
    labels[Role::PanelOfFolders.input_value() as usize] = ("panel de carpetas", "directory pane");
    labels[Role::AreaOfDrawing.input_value() as usize] = ("área de dibujo", "drawing area");
    labels[Role::SelectorOfFiles.input_value() as usize] = ("selector de archivos", "file chooser");
    labels[Role::Padding.input_value() as usize] = ("relleno", "filler");
    labels[Role::TraversableWithFocus.input_value() as usize] =
        ("recorrible con foco", "focusable");
    labels[Role::SelectorOfSource.input_value() as usize] = ("selector de fuente", "font chooser");
    labels[Role::Pane.input_value() as usize] = ("ventana", "window");
    labels[Role::WindowOfApplication.input_value() as usize] = ("ventana", "window");
    labels[Role::PanelOfGlass.input_value() as usize] = ("panel de vidrio", "glass pane");
    labels[Role::ContainerHtml.input_value() as usize] = ("contenedor html", "HTML container");
    labels[Role::Icon.input_value() as usize] = ("icono", "icon");
    labels[Role::AccessibleImage.input_value() as usize] = ("imagen", "image");
    labels[Role::WindowInternal.input_value() as usize] = ("ventana interna", "internal frame");
    labels[Role::Caption.input_value() as usize] = ("etiqueta", "label");
    labels[Role::PanelInLayers.input_value() as usize] = ("panel en capas", "layered pane");
    labels[Role::List.input_value() as usize] = ("lista", "list");
    labels[Role::ElementOfList.input_value() as usize] = ("elemento de lista", "list item");
    labels[Role::Menu.input_value() as usize] = ("menú", "menu");
    labels[Role::BarOfMenus.input_value() as usize] = ("barra de menús", "menu bar");
    labels[Role::ElementOfMenu.input_value() as usize] = ("elemento de menú", "menu item");
    labels[Role::PanelOfOptions.input_value() as usize] = ("panel de opciones", "option pane");
    labels[Role::Tab.input_value() as usize] = ("pestaña", "tab");
    labels[Role::ListOfTabs.input_value() as usize] = ("lista de pestañas", "tab list");
    labels[Role::Panel.input_value() as usize] = ("panel", "panel");
    labels[Role::FieldOfPassword.input_value() as usize] =
        ("campo de contraseña", "password field");
    labels[Role::MenuPopup.input_value() as usize] = ("menú emergente", "popup menu");
    labels[Role::BarOfProgress.input_value() as usize] = ("barra de progreso", "progress bar");
    labels[Role::ControlButton.input_value() as usize] = ("botón", "button");
    labels[Role::ButtonOfOption.input_value() as usize] = ("botón de opción", "radio button");
    labels[Role::ElementOfMenuOfOption.input_value() as usize] =
        ("elemento de menú de opción", "radio menu item");
    labels[Role::PanelRoot.input_value() as usize] = ("panel raíz", "root pane");
    labels[Role::HeaderOfRow.input_value() as usize] = ("encabezado de fila", "row header");
    labels[Role::HeaderOfRowOfTable.input_value() as usize] = ("encabezado de fila", "row header");
    labels[Role::BarOfDisplacement.input_value() as usize] =
        ("barra de desplazamiento", "scroll bar");
    labels[Role::PanelWithDisplacement.input_value() as usize] =
        ("panel con desplazamiento", "scroll pane");
    labels[Role::Separator.input_value() as usize] = ("separador", "separator");
    labels[Role::ControlSlider.input_value() as usize] = ("control deslizante", "slider");
    labels[Role::FieldNumeric.input_value() as usize] = ("campo numérico", "spin button");
    labels[Role::PanelDivided.input_value() as usize] = ("panel dividido", "split pane");
    labels[Role::BarOfState.input_value() as usize] = ("barra de estado", "status bar");
    labels[Role::Grid.input_value() as usize] = ("tabla", "table");
    labels[Role::SpreadsheetCell.input_value() as usize] = ("celda", "cell");
    labels[Role::ElementOfMenuDetachable.input_value() as usize] =
        ("elemento de menú desprendible", "tear-off menu item");
    labels[Role::Terminal.input_value() as usize] = ("terminal", "terminal");
    labels[Role::TextContent.input_value() as usize] = ("texto", "text");
    labels[Role::ButtonOfToggle.input_value() as usize] = ("botón de alternancia", "toggle button");
    labels[Role::BarOfTools.input_value() as usize] = ("barra de herramientas", "tool bar");
    labels[Role::MessagePopup.input_value() as usize] = ("mensaje emergente", "tool tip");
    labels[Role::Tree.input_value() as usize] = ("árbol", "tree");
    labels[Role::TableInTree.input_value() as usize] = ("tabla en árbol", "tree table");
    labels[Role::Unknown.input_value() as usize] = ("desconocido", "unknown");
    labels[Role::View.input_value() as usize] = ("vista", "viewport");
    labels[Role::Expanded.input_value() as usize] = ("extendido", "extended");
    labels[Role::Header.input_value() as usize] = ("encabezado", "header");
    labels[Role::Foot.input_value() as usize] = ("pie", "footer");
    labels[Role::Paragraph.input_value() as usize] = ("párrafo", "paragraph");
    labels[Role::Rule.input_value() as usize] = ("regla", "ruler");
    labels[Role::ApplicationInstance.input_value() as usize] = ("aplicación", "application");
    labels[Role::Autocompletado.input_value() as usize] = ("autocompletado", "autocomplete");
    labels[Role::BarOfEdition.input_value() as usize] = ("barra de edición", "edit bar");
    labels[Role::ObjectEmbedded.input_value() as usize] = ("objeto incrustado", "embedded object");
    labels[Role::FieldOfText.input_value() as usize] = ("campo de texto", "text field");
    labels[Role::Graphic.input_value() as usize] = ("gráfico", "chart");
    labels[Role::Legend.input_value() as usize] = ("leyenda", "caption");
    labels[Role::DocumentText.input_value() as usize] = ("documento", "document");
    labels[Role::Title.input_value() as usize] = ("título", "heading");
    labels[Role::Page.input_value() as usize] = ("página", "page");
    labels[Role::Section.input_value() as usize] = ("sección", "section");
    labels[Role::ObjectRedundant.input_value() as usize] =
        ("objeto redundante", "redundant object");
    labels[Role::InputForm.input_value() as usize] = ("formulario", "form");
    labels[Role::Link.input_value() as usize] = ("enlace", "link");
    labels[Role::WindowOfMethodOfInput.input_value() as usize] =
        ("ventana de método de entrada", "input method window");
    labels[Role::Row.input_value() as usize] = ("fila", "row");
    labels[Role::ElementOfTree.input_value() as usize] = ("elemento de árbol", "tree item");
    labels[Role::SheetOfCalculo.input_value() as usize] = ("hoja de cálculo", "spreadsheet");
    labels[Role::Presentation.input_value() as usize] = ("presentación", "presentation");
    labels[Role::DocumentOfText.input_value() as usize] = ("documento de texto", "text document");
    labels[Role::DocumentWeb.input_value() as usize] = ("documento web", "web document");
    labels[Role::Mail.input_value() as usize] = ("correo", "email");
    labels[Role::Comment.input_value() as usize] = ("comentario", "comment");
    labels[Role::FrameOfList.input_value() as usize] = ("cuadro de lista", "list box");
    labels[Role::ObjectGroup.input_value() as usize] = ("grupo", "group");
    labels[Role::MapOfImage.input_value() as usize] = ("mapa de imagen", "image map");
    labels[Role::Notification.input_value() as usize] = ("notificación", "notification");
    labels[Role::BarOfInformation.input_value() as usize] = ("barra de información", "info bar");
    labels[Role::BarOfLevel.input_value() as usize] = ("barra de nivel", "level bar");
    labels[Role::BarOfTitle.input_value() as usize] = ("barra de título", "title bar");
    labels[Role::Quote.input_value() as usize] = ("cita", "blockquote");
    labels[Role::Audio.input_value() as usize] = ("audio", "audio");
    labels[Role::Video.input_value() as usize] = ("video", "video");
    labels[Role::Definition.input_value() as usize] = ("definición", "definition");
    labels[Role::Article.input_value() as usize] = ("artículo", "article");
    labels[Role::PointOfReference.input_value() as usize] = ("punto de referencia", "landmark");
    labels[Role::Record.input_value() as usize] = ("registro", "log");
    labels[Role::Marquee.input_value() as usize] = ("marquesina", "marquee");
    labels[Role::Mathematics.input_value() as usize] = ("matemática", "math");
    labels[Role::Rating.input_value() as usize] = ("calificación", "rating");
    labels[Role::Timer.input_value() as usize] = ("temporizador", "timer");
    labels[Role::TextStatic.input_value() as usize] = ("texto estático", "static text");
    labels[Role::Fraction.input_value() as usize] = ("fracción", "fraction");
    labels[Role::Root.input_value() as usize] = ("raíz", "root");
    labels[Role::Subscript.input_value() as usize] = ("subíndice", "subscript");
    labels[Role::Superscript.input_value() as usize] = ("superíndice", "superscript");
    labels[Role::ListOfDescriptions.input_value() as usize] =
        ("lista de descripciones", "description list");
    labels[Role::WordForm.input_value() as usize] = ("término", "term");
    labels[Role::Description.input_value() as usize] = ("descripción", "description");
    labels[Role::NoteToTheFoot.input_value() as usize] = ("nota al pie", "footnote");
    labels[Role::TextDeleted.input_value() as usize] = ("texto eliminado", "deleted text");
    labels[Role::TextInserted.input_value() as usize] = ("texto insertado", "inserted text");
    labels[Role::Highlighted.input_value() as usize] = ("resaltado", "highlight");
    labels[Role::Suggestion.input_value() as usize] = ("sugerencia", "suggestion");
    labels[Role::ButtonWithMenu.input_value() as usize] = ("botón con menú", "menu button");
    labels[Role::Switch.input_value() as usize] = ("interruptor", "switch");
    labels
};

/// Returns the Spanish name of an accessible role.
#[must_use]
pub const fn text_role(role: Role) -> &'static str {
    role_text(SessionLanguage::Spanish, role)
}

pub(crate) const fn role_text(language: SessionLanguage, role: Role) -> &'static str {
    let index = role.input_value() as usize;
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
