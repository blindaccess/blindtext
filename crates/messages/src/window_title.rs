//! The title, the status bar and the default button of the active window, read on request.

use std::fmt::{self, Write};

use crate::language::SessionLanguage;

/// Says the title of the window or dialog of the focus, or that it has none.
///
/// # Errors
/// Propagates the buffer write error.
pub fn write_window_title(
    destination: &mut impl Write,
    title: Option<&str>,
    language: SessionLanguage,
) -> fmt::Result {
    match title.map(str::trim).filter(|title| !title.is_empty()) {
        // as in the focus announcement, the name goes to the voice as is
        Some(title) => destination.write_str(title),
        None => destination.write_str(language.text("Sin título", "No title")),
    }
}

/// Says the parts of the status bar separated by commas, or that the window has none.
///
/// # Errors
/// Propagates the buffer write error.
pub fn write_status_bar<'a>(
    destination: &mut impl Write,
    parts: impl Iterator<Item = &'a str>,
    language: SessionLanguage,
) -> fmt::Result {
    let mut written = false;
    for part in parts.map(str::trim).filter(|part| !part.is_empty()) {
        if written {
            destination.write_str(", ")?;
        }
        destination.write_str(part)?;
        written = true;
    }
    if !written {
        destination.write_str(language.text("Sin barra de estado", "No status bar"))?;
    }
    Ok(())
}

/// Says that the window has a status bar, and that nothing is written in it.
///
/// # Errors
/// Propagates the buffer write error.
pub fn write_empty_status_bar(
    destination: &mut impl Write,
    language: SessionLanguage,
) -> fmt::Result {
    destination.write_str(language.text("Barra de estado vacía", "Empty status bar"))
}

/// What the detailed «dónde estoy» adds after the focus.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DetailHeading {
    Window,
    StatusBar,
}

/// Writes the heading of a part of the detailed «dónde estoy», after a full stop.
///
/// # Errors
/// Propagates the buffer write error.
pub fn write_detail_heading(
    destination: &mut impl Write,
    heading: DetailHeading,
    language: SessionLanguage,
) -> fmt::Result {
    let text = match heading {
        DetailHeading::Window => language.text("Ventana", "Window"),
        DetailHeading::StatusBar => language.text("Barra de estado", "Status bar"),
    };
    destination.write_str(". ")?;
    destination.write_str(text)?;
    destination.write_str(": ")
}

/// Says the size and position of the focus in the window, or that they could not be known.
///
/// # Errors
/// Propagates the buffer write error.
pub fn write_size_position(
    destination: &mut impl Write,
    extents: Option<(i32, i32, i32, i32)>,
    language: SessionLanguage,
) -> fmt::Result {
    let Some((x, y, width, height)) = extents else {
        return destination.write_str(language.text(
            "Tamaño y posición desconocidos",
            "Size and position unknown",
        ));
    };
    let template = language.text(
        "{0} por {1} píxeles, en {2} y {3}",
        "{0} by {1} pixels, at {2} and {3}",
    );
    let mut parts = template.split('{');
    destination.write_str(parts.next().unwrap_or_default())?;
    for part in parts {
        let (index, rest) = part.split_at(2);
        let value = match index {
            "0}" => width,
            "1}" => height,
            "2}" => x,
            _ => y,
        };
        write!(destination, "{value}{rest}")?;
    }
    Ok(())
}

/// Says that the window has no default button.
///
/// # Errors
/// Propagates the buffer write error.
pub fn write_no_default_button(
    destination: &mut impl Write,
    language: SessionLanguage,
) -> fmt::Result {
    destination.write_str(language.text("Sin botón por defecto", "No default button"))
}

#[cfg(test)]
mod test_suite {
    use super::{
        DetailHeading, write_detail_heading, write_no_default_button, write_size_position,
        write_status_bar, write_window_title,
    };
    use crate::language::SessionLanguage;

    // Read the title as it is, and say when the window has none.
    #[test]
    fn says_the_title_or_its_absence() {
        let mut output = String::new();
        write_window_title(
            &mut output,
            Some("Untitled 1 — LibreOffice Writer"),
            SessionLanguage::Spanish,
        )
        .unwrap();
        assert_eq!(output, "Untitled 1 — LibreOffice Writer");
        for (language, expected) in [
            (SessionLanguage::Spanish, "Sin título"),
            (SessionLanguage::English, "No title"),
        ] {
            output.clear();
            write_window_title(&mut output, Some("  "), language).unwrap();
            assert_eq!(output, expected);
        }
    }

    // Join the parts of the status bar and say when there are none.
    #[test]
    fn joins_the_parts_of_the_status_bar() {
        let mut output = String::new();
        write_status_bar(
            &mut output,
            ["Page 1 of 1", " ", "12 words, 60 characters"].into_iter(),
            SessionLanguage::Spanish,
        )
        .unwrap();
        assert_eq!(output, "Page 1 of 1, 12 words, 60 characters");
        output.clear();
        write_status_bar(&mut output, [""].into_iter(), SessionLanguage::English).unwrap();
        assert_eq!(output, "No status bar");
        output.clear();
        write_no_default_button(&mut output, SessionLanguage::Spanish).unwrap();
        assert_eq!(output, "Sin botón por defecto");
    }

    // Size and position in the window, and the message when they are unknown.
    #[test]
    fn says_size_and_position() {
        let mut output = String::new();
        write_size_position(
            &mut output,
            Some((12, 40, 300, 28)),
            SessionLanguage::Spanish,
        )
        .unwrap();
        assert_eq!(output, "300 por 28 píxeles, en 12 y 40");
        output.clear();
        write_size_position(&mut output, None, SessionLanguage::English).unwrap();
        assert_eq!(output, "Size and position unknown");
    }

    // The detailed location names each part it adds after the focus.
    #[test]
    fn heads_each_detail() {
        let mut output = String::from("Nombre, texto");
        write_detail_heading(&mut output, DetailHeading::Window, SessionLanguage::Spanish).unwrap();
        output.push_str("Opciones");
        write_detail_heading(
            &mut output,
            DetailHeading::StatusBar,
            SessionLanguage::English,
        )
        .unwrap();
        assert_eq!(output, "Nombre, texto. Ventana: Opciones. Status bar: ");
    }
}
