//! The real reader's texts.

use std::borrow::Cow;
use std::fmt::Write as _;

use domain::{TextFixed, VoiceName, whole_words};

use crate::language::SessionLanguage;
use crate::speak_focus::write_name;

/// Describe the reader handoff option.
pub const HELP_REPLACE: &str = "Reemplaza el lector BlindText que está activo en esta sesión.";

/// Explain why the reader could not take ownership of the session.
#[must_use]
pub const fn reader_ownership_failure(language: SessionLanguage) -> &'static str {
    language.text(
        "No pude tomar el control del lector en esta sesión.",
        "Unable to take control of the reader in this session.",
    )
}

/// Explain how to take over from a reader that is already running.
#[must_use]
pub const fn reader_already_running(language: SessionLanguage) -> &'static str {
    language.text(
        "BlindText ya está activo. Para reemplazarlo, usá blindtext --replace.",
        "BlindText is already running. Use blindtext --replace to take over.",
    )
}

// Explain the latency of the Bluetooth output in the current session language.
#[must_use]
pub const fn bluetooth_audio_notice(language: SessionLanguage) -> &'static str {
    language.text(
        "El audio sale por Bluetooth. La respuesta de la voz puede demorar más.",
        "Audio is routed through Bluetooth. Speech may respond more slowly.",
    )
}

/// Announces that the review has no other live-region message.
#[must_use]
pub const fn live_region_history_boundary(language: SessionLanguage) -> &'static str {
    language.text(
        "No hay otro aviso de región viva.",
        "There is no other live region announcement.",
    )
}

/// A requested voice that could not load, so eSpeak does its work.
#[derive(Clone, Copy)]
pub enum MissingVoice {
    /// One that the user added.
    Installed(VoiceName),
    Daniela,
    Rhvoice,
    /// The small neural voice of navigation in the mixed voice.
    Navigation,
}

impl MissingVoice {
    /// The greeting that says which voice is missing.
    #[must_use]
    pub fn notice(self, language: SessionLanguage) -> Cow<'static, str> {
        let (spanish, english) = match self {
            Self::Installed(name) => return crate::voices::unavailable(&name, language).into(),
            Self::Daniela => (
                READER_ACTIVE_WITHOUT_DANIELA,
                "Screen reader active. Daniela is unavailable. Using eSpeak.",
            ),
            Self::Navigation => (
                READER_ACTIVE_WITHOUT_NAVIGATION,
                "Screen reader active. The navigation voice is unavailable. Using eSpeak to navigate.",
            ),
            Self::Rhvoice => (
                READER_ACTIVE_WITHOUT_RHVOICE,
                "Screen reader active. RHVoice with Mateo is unavailable. Using eSpeak.",
            ),
        };
        language.text(spanish, english).into()
    }
}

/// Short announcements spoken by the reader.
#[derive(Clone, Copy)]
pub enum ReaderAnnouncement {
    Active,
    KeyboardOccupied,
    /// Something that is not Orca has the keyboard.
    KeyboardTaken,
    AudioWithoutRealtime,
    InvalidConfiguration,
    Closed,
    Blank,
    HelpPopupAvailable,
    ActionReady,
}

impl ReaderAnnouncement {
    #[must_use]
    pub const fn text(self, language: SessionLanguage) -> &'static str {
        let (spanish, english) = match self {
            Self::Active => (READER_ACTIVE, "Screen reader active."),
            Self::KeyboardOccupied => (
                ORCA_OCCUPIES_THE_KEYBOARD,
                "Orca is active and has control of the keyboard. BlindText will take control when you close Orca.",
            ),
            Self::KeyboardTaken => (
                "Otro programa tiene el teclado. BlindText lo tomará cuando quede libre.",
                "Another program has control of the keyboard. BlindText will take control when it is free.",
            ),
            Self::AudioWithoutRealtime => (
                crate::speak_focus::NOTICE_WITHOUT_TIME_REAL,
                "Audio is running without real-time scheduling. Latency may increase.",
            ),
            Self::InvalidConfiguration => (
                READER_ACTIVE_WITH_NOTICE_CONFIGURATION,
                "Screen reader active. Check the configuration errors with blindtext config show.",
            ),
            Self::Closed => (READER_CLOSED, "Screen reader closed."),
            Self::Blank => ("en blanco", "blank"),
            Self::HelpPopupAvailable => (HELP_POPUP_AVAILABLE, "popup help available"),
            Self::ActionReady => (ACTION_LIST_FOR_ACTIVATE, "action ready to activate"),
        };
        language.text(spanish, english)
    }
}

/// What it says at startup, as soon as there is voice.
pub const READER_ACTIVE: &str = "Lector activo.";

/// Said instead of the greeting when another reader, such as Orca, has the keyboard monitor.
pub const ORCA_OCCUPIES_THE_KEYBOARD: &str =
    "Orca está activo y tiene el teclado. BlindText tomará el teclado cuando cierres Orca.";

/// What it says at startup if the preferences file had something that could not be used; the detail
/// is left in the service journal and in `blindtext config show`.
pub const READER_ACTIVE_WITH_NOTICE_CONFIGURATION: &str =
    "Lector activo. La configuración tiene errores: revisala con blindtext config ver.";

/// What it says at startup when Daniela was requested and her files are missing: the reader keeps
/// using eSpeak (decision 0072).
pub const READER_ACTIVE_WITHOUT_DANIELA: &str =
    "Lector activo. Daniela no está disponible: el lector habla con eSpeak.";

/// Help for the device option.
pub const DANIELA_DEVICE: &str =
    "Dónde se calcula Daniela: cpu, openvino-cpu, openvino-gpu u openvino-npu.";

/// Spoken and logged when Daniela leaves the requested device.
#[must_use]
pub const fn daniela_device_failed(language: SessionLanguage) -> &'static str {
    language.text(
        "Daniela no pudo usar OpenVINO en el dispositivo elegido y sigue en el procesador.",
        "Daniela could not use OpenVINO on the chosen device and continues on the processor.",
    )
}

/// Startup notice when `RHVoice` with Mateo is not available.
pub const READER_ACTIVE_WITHOUT_NAVIGATION: &str =
    "Lector activo. La voz de navegación no está disponible. Se navega con eSpeak.";

pub const READER_ACTIVE_WITHOUT_RHVOICE: &str =
    "Lector activo. RHVoice con Mateo no está disponible. El lector habla con eSpeak.";

/// What it says on closing, with its shortcut.
pub const READER_CLOSED: &str = "Lector cerrado.";

/// What flat review says about its own state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewNotice {
    Active,
    ActivePartial,
    Inactive,
    WithoutText,
    InProgress,
    PartialView,
    /// The place of a jump has no lines, and the review is still in the one of before.
    PlaceWithoutText,
}

impl ReviewNotice {
    #[must_use]
    pub const fn text(self, language: SessionLanguage) -> &'static str {
        let (spanish, english) = match self {
            Self::Active => ("Revisión plana activada.", "Flat review on."),
            Self::ActivePartial => (
                "Revisión plana activada. Vista parcial.",
                "Flat review on. Partial view.",
            ),
            Self::Inactive => ("Revisión plana desactivada.", "Flat review off."),
            Self::WithoutText => (
                "No hay texto visible para revisar.",
                "There is no visible text to review.",
            ),
            Self::InProgress => ("Buscando texto visible.", "Looking for visible text."),
            Self::PartialView => ("Vista parcial.", "Partial view."),
            Self::PlaceWithoutText => (
                "No encontré el texto de ese lugar. La revisión sigue en el anterior.",
                "The text of that place was not found. The review is still in the one before.",
            ),
        };
        language.text(spanish, english)
    }
}

/// Announces which keyboard mode the compositor confirmed.
#[must_use]
pub const fn web_navigation_mode(language: SessionLanguage, navigation: bool) -> &'static str {
    match (language, navigation) {
        (SessionLanguage::Spanish, true) => "Modo navegación.",
        (SessionLanguage::Spanish, false) => "Modo foco.",
        (SessionLanguage::English, true) => "Browse mode.",
        (SessionLanguage::English, false) => "Focus mode.",
    }
}

/// Notice when the reviewed strip contains no text.
#[must_use]
pub const fn audit_empty_row(language: SessionLanguage) -> &'static str {
    match language {
        SessionLanguage::Spanish => "Línea vacía.",
        SessionLanguage::English => "Blank line.",
    }
}

/// Notice when the reviewed place comes after the last letter of a line.
#[must_use]
pub const fn review_line_end(language: SessionLanguage) -> &'static str {
    language.text("Fin de la línea.", "End of the line.")
}

/// Notice when trying to leave the view's boundaries.
#[must_use]
pub const fn audit_boundary(language: SessionLanguage) -> &'static str {
    match language {
        SessionLanguage::Spanish => "Límite de la revisión.",
        SessionLanguage::English => "Review boundary.",
    }
}

/// «Where am I» notice when the object offers help without accessible text.
pub const HELP_POPUP_AVAILABLE: &str = "ayuda emergente disponible";

/// «Where am I» notice when the object is armed to activate its action.
pub const ACTION_LIST_FOR_ACTIVATE: &str = "acción lista para activar";

/// What `blindtext --help` says of the program.
pub const HELP_PROGRAM: &str = "lector de pantalla para Linux.";

/// Help for the `blindtext` command without a subcommand and for its synonym `blindtext reader`.
pub const HELP_READER: &str = "Arranca el lector de pantalla. Dice el nombre y el rol del objeto que recibe el foco y corta lo anterior. Es el modo por omisión cuando `blindtext` no lleva subcomando.";

/// Help for the `--voice` option.
pub const HELP_SPEECH: &str = "Elija `espeak`, `daniela`, `mixta` (eSpeak al navegar y Daniela en Decir todo) o `rhvoice` (Mateo). El lector usa la preferencia guardada o eSpeak por omisión. Si la voz elegida no está disponible, el lector avisa y usa eSpeak.";

/// Help for the `--onnxruntime` option.
pub const HELP_ONNXRUNTIME: &str = "ruta absoluta a la biblioteca de ONNX Runtime que usa daniela; sin esta opción se usa la del paquete, ~/.local/lib/blindtext/libonnxruntime.so.";

/// Help for the `--voices` option.
pub const HELP_VOICES: &str = "ruta absoluta a la carpeta de una voz de Piper; sin esta opción se usa ~/.local/share/blindtext/voces/es_AR-daniela-high.";

/// Help of the option `--navigation-voice`.
pub const HELP_NAVIGATION_VOICE: &str = "ruta absoluta a la carpeta de una voz de Piper para navegar con la voz mixta; sin esta opción navega eSpeak. la carpeta y sus archivos llevan el mismo nombre.";

/// Help for the `--daniela-package` option.
pub const HELP_PACKAGE_DANIELA: &str =
    "ruta absoluta al paquete local de Daniela para el eco de caracteres.";

/// Help for the `--daniela-threads` option. Pitch option of the neural engine.
pub const HELP_TONE_DANIELA: &str =
    "Frecuencia fundamental de Daniela en porcentaje, de 80 a 125. 100 usa su tono original.";

pub const HELP_THREADS_DANIELA: &str = "cuántos hilos de inferencia usa daniela: cero deja los dos de por omisión, que son los que no le quitan turno al audio (medición del 2026-11-23). no conviene pasar de dos en una máquina de pocos núcleos.";

/// What is said when `--onnxruntime`, `--voices` or `--daniela-package` do not carry a valid path.
#[must_use]
pub const fn path_rule(language: SessionLanguage) -> &'static str {
    language.text(
        "la ruta tiene que ser absoluta, empezar con / y no estar vacía.",
        "the path must be absolute, start with / and not be empty.",
    )
}

/// Help for the `--compatibility` option.
pub const HELP_COMPATIBILITY: &str = "deja en la línea de comandos el argumento exacto que otro programa busca para reconocer a su lector: `orca` hace que Chromium active su accesibilidad como si fuera Orca (decisión d08). no cambia nada más del lector.";

/// Help for the optional residency of the Daniela models.
pub const HELP_BLOCK_WEIGHTS_DANIELA: &str =
    "mantiene residentes los modelos de Daniela; si no puede bloquearlos, usa eSpeak.";

/// Help for Daniela's synthesis speed.
pub const HELP_SPEED_DANIELA: &str =
    "Velocidad de síntesis de Daniela en porcentaje (50 a 300; 100 conserva la original)";
/// Help for the optional eSpeak selection threshold.
pub const HELP_THRESHOLD_ESPEAK_DANIELA: &str =
    "Usa eSpeak si la velocidad de Daniela supera este porcentaje (50 a 300)";
/// Help for Daniela's temporal duration.
pub const HELP_DURATION_DANIELA: &str =
    "Duración temporal del audio de Daniela en porcentaje (55 a 150; 100 conserva la original)";

/// Writes a brief loading notice and the available title.
///
/// # Errors
/// Propagates the buffer write error.
pub fn write_summary_load(
    destination: &mut impl std::fmt::Write,
    window_title: Option<&str>,
    language: SessionLanguage,
) -> std::fmt::Result {
    destination.write_str(language.text("Documento cargado", "Document loaded"))?;
    if let Some(window_title) = window_title
        .map(str::trim)
        .filter(|window_title| !window_title.is_empty())
    {
        destination.write_str(", ")?;
        write_name(destination, window_title, language)?;
    }
    Ok(())
}

/// Writes the notice for a selected link and its available name.
///
/// # Errors
/// Propagates the buffer write error.
pub fn write_link_selected<const N: usize>(
    destination: &mut TextFixed<N>,
    (object_name, is_cut): (&str, bool),
    language: SessionLanguage,
) -> std::fmt::Result {
    let object_name = object_name.trim();
    if object_name.is_empty() {
        destination.write_str(language.text("Enlace seleccionado", "Link selected"))?;
    } else {
        let status = language.text("enlace seleccionado", "link selected");
        let room = N.saturating_sub(status.len() + ", ".len());
        if !is_cut && object_name.len() <= room {
            return write!(destination, "{object_name}, {status}");
        }
        // a name that does not fit leaves its place to what has happened, and says so
        let more = name_cut(language);
        let room = object_name.floor_char_boundary(room.saturating_sub(more.len()));
        let name = whole_words(&object_name[..room]);
        write!(destination, "{name}{more}, {status}")?;
    }
    Ok(())
}

/// Result of the command that links focus and review.
pub enum ReviewFocusNotice {
    Following,
    AtFocus,
    Moved,
    OutsideView,
    /// The line under the review went away before the focus could go there.
    PlaceGone,
    Unavailable,
}

impl ReviewFocusNotice {
    /// Indicates which point changed or why it could not be moved.
    #[must_use]
    pub const fn text(self, language: SessionLanguage) -> &'static str {
        let (spanish, english) = match self {
            Self::Following => ("Revisión en el cursor.", "Review at the caret."),
            Self::AtFocus => ("Revisión en el foco.", "Review at the focus."),
            Self::Moved => ("Foco en la revisión.", "Focus at review."),
            Self::OutsideView => (
                "Posición fuera del texto visible.",
                "Position outside visible text.",
            ),
            Self::PlaceGone => (
                "Ese lugar ya no está. El foco no se movió.",
                "That place is gone. The focus did not move.",
            ),
            Self::Unavailable => (
                "No se pudo mover el foco o la revisión.",
                "Could not move focus or review.",
            ),
        };
        language.text(spanish, english)
    }
}

/// Describes the browser's limit when the mirror does not know the destination.
#[must_use]
pub const fn object_navigation_unavailable(language: SessionLanguage) -> &'static str {
    language.text(
        "No hay otro objeto disponible.",
        "No other object is available.",
    )
}

/// Status phrases of the reviewed-text search.
pub enum ReviewSearchNotice {
    NeedQuery,
    NoMatch,
    Match,
}

impl ReviewSearchNotice {
    /// Translates the search result into the session language.
    #[must_use]
    pub const fn text(self, language: SessionLanguage) -> &'static str {
        let (spanish, english) = match self {
            Self::NeedQuery => (
                "Copiá el texto que querés buscar en la revisión.",
                "Copy the text you want to find in flat review.",
            ),
            Self::NoMatch => (
                "No hay coincidencias en esa dirección.",
                "No matches in that direction.",
            ),
            Self::Match => ("Coincidencia.", "Match."),
        };
        language.text(spanish, english)
    }
}

/// The session bus did not turn accessibility on.
#[must_use]
pub const fn session_bus_failed(language: SessionLanguage) -> &'static str {
    language.text(
        "aviso: el bus de la sesión no encendió la accesibilidad; el lector sigue sin él.",
        "warning: the session bus did not turn accessibility on; the reader goes on without it.",
    )
}

/// Say that an object was activated.
#[must_use]
pub const fn object_activated(language: SessionLanguage) -> &'static str {
    language.text("Objeto activado.", "Object activated.")
}

/// Phrases for table navigation input, output and limit.
pub enum TableNavigationNotice {
    Enabled,
    Disabled,
    Outside,
    Boundary,
    /// The application did not answer.
    Unavailable,
}

impl TableNavigationNotice {
    /// Presents the status in the reader's language.
    #[must_use]
    pub const fn text(self, language: SessionLanguage) -> &'static str {
        let (spanish, english) = match self {
            Self::Enabled => ("Navegación de tablas activada.", "Table navigation on."),
            Self::Disabled => ("Navegación de tablas desactivada.", "Table navigation off."),
            Self::Outside => (
                "No hay una tabla en el punto de revisión.",
                "No table at the review position.",
            ),
            Self::Boundary => (
                "No hay una celda en esa dirección.",
                "No cell in that direction.",
            ),
            Self::Unavailable => ("No disponible.", "Not available."),
        };
        language.text(spanish, english)
    }
}

/// Confirms whether rows are read whole when moving vertically.
#[must_use]
pub const fn table_row_reading(whole_rows: bool, language: SessionLanguage) -> &'static str {
    if whole_rows {
        language.text("Lectura de filas enteras.", "Reading whole rows.")
    } else {
        language.text("Lectura de celdas.", "Reading cells.")
    }
}

/// Say that a row has more than what was read.
#[must_use]
pub const fn table_row_cut(language: SessionLanguage) -> &'static str {
    language.text("Hay más columnas.", "There are more columns.")
}

/// Say that a line has more than what was read.
#[must_use]
pub const fn text_cut(language: SessionLanguage) -> &'static str {
    language.text("Hay más texto.", "There is more text.")
}

/// Follows a text that has more than what was read.
#[must_use]
pub const fn sentence_cut(language: SessionLanguage) -> &'static str {
    language.text(". Hay más texto.", ". There is more text.")
}

/// Follows a name that has more than what was read.
#[must_use]
pub const fn name_cut(language: SessionLanguage) -> &'static str {
    language.text(", hay más texto", ", there is more text")
}

/// Headers the user pins over a table that does not mark them.
#[derive(Clone, Copy)]
pub enum DynamicHeadersNotice {
    ColumnHeadersRow(usize),
    RowHeadersColumn(usize),
    ColumnHeadersCleared,
    RowHeadersCleared,
}

/// Confirms the header change with the position counted from one.
/// # Errors
/// Propagates the destination's write error.
pub fn write_dynamic_headers(
    out: &mut impl std::fmt::Write,
    notice: DynamicHeadersNotice,
    language: SessionLanguage,
) -> std::fmt::Result {
    match notice {
        DynamicHeadersNotice::ColumnHeadersRow(row) => write!(
            out,
            "{} {row}.",
            language.text("Encabezados de columna en la fila", "Column headers in row")
        ),
        DynamicHeadersNotice::RowHeadersColumn(column) => write!(
            out,
            "{} {column}.",
            language.text("Encabezados de fila en la columna", "Row headers in column")
        ),
        DynamicHeadersNotice::ColumnHeadersCleared => out.write_str(language.text(
            "Encabezados de columna de la tabla.",
            "Table column headers.",
        )),
        DynamicHeadersNotice::RowHeadersCleared => {
            out.write_str(language.text("Encabezados de fila de la tabla.", "Table row headers."))
        }
    }
}

/// Writes the names of the headers the table published. An empty one does not exist, and one that is
/// not given could not be read.
/// # Errors
/// Propagates the destination's write error.
pub fn write_table_headers(
    out: &mut impl std::fmt::Write,
    row: Option<&str>,
    column: Option<&str>,
    language: SessionLanguage,
) -> std::fmt::Result {
    let (row, column) = (row.map(str::trim), column.map(str::trim));
    if row == Some("") && column == Some("") {
        return out
            .write_str(language.text("Sin encabezados disponibles.", "No headers available."));
    }
    let unread_row = language.text(
        "No se pudo leer el encabezado de la fila.",
        "Could not read the row header.",
    );
    let unread_column = language.text(
        "No se pudo leer el encabezado de la columna.",
        "Could not read the column header.",
    );
    write_header(out, row, language.text("Fila", "Row"), unread_row)?;
    if row != Some("") && column != Some("") {
        out.write_char(' ')?;
    }
    write_header(
        out,
        column,
        language.text("Columna", "Column"),
        unread_column,
    )
}

// Write one header with its kind, or that it could not be read.
fn write_header(
    out: &mut impl std::fmt::Write,
    name: Option<&str>,
    kind: &str,
    unread: &str,
) -> std::fmt::Result {
    match name {
        Some("") => Ok(()),
        Some(name) => write!(out, "{kind} {name}."),
        None => out.write_str(unread),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        DynamicHeadersNotice, TextFixed, write_dynamic_headers, write_link_selected,
        write_summary_load, write_table_headers,
    };
    use crate::language::SessionLanguage;

    // A page whose title does not fit says so, and leaves room for its summary.
    #[test]
    fn a_long_title_of_a_page_is_cut_by_words() {
        let mut text = TextFixed::<256>::new();
        let title = "title ".repeat(50);
        write_summary_load(&mut text, Some(&title), SessionLanguage::English).unwrap();
        assert!(!text.trimmed());
        assert!(
            text.as_str().ends_with("title, there is more text"),
            "{text:?}"
        );
    }

    // What happened to a link is said however long its name is.
    #[test]
    fn a_long_name_leaves_place_to_the_link() {
        let long = "name ".repeat(40);
        for (name, is_cut, said) in [
            ("News", false, "News, link selected"),
            (
                "News of to",
                true,
                "News of, there is more text, link selected",
            ),
            ("", false, "Link selected"),
            (
                long.as_str(),
                false,
                "name, there is more text, link selected",
            ),
        ] {
            let mut text = TextFixed::<64>::new();
            write_link_selected(&mut text, (name, is_cut), SessionLanguage::English).unwrap();
            assert!(!text.trimmed() && text.as_str().ends_with(said), "{text:?}");
        }
    }

    // A header that was not read is told apart from one that does not exist.
    #[test]
    fn a_header_that_was_not_read_is_told() {
        let say = |row, column| {
            let mut out = String::new();
            write_table_headers(&mut out, row, column, SessionLanguage::Spanish).unwrap();
            out
        };
        assert_eq!(
            say(Some("Enero"), Some("Total")),
            "Fila Enero. Columna Total."
        );
        assert_eq!(say(Some(""), Some("")), "Sin encabezados disponibles.");
        let missing = "No se pudo leer el encabezado de la columna.";
        assert_eq!(say(Some("Enero"), None), format!("Fila Enero. {missing}"));
        assert_eq!(say(Some(""), None), missing);
    }

    #[test]
    fn counts_fixed_headers_from_one() {
        let mut out = String::new();
        let notice = DynamicHeadersNotice::ColumnHeadersRow(1);
        assert!(write_dynamic_headers(&mut out, notice, SessionLanguage::Spanish).is_ok());
        assert_eq!(out, "Encabezados de columna en la fila 1.");
    }
}
