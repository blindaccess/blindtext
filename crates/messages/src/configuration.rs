//! Texts for `blindtext config` and for the notices of the preferences file (f31.001, f31.005).
//!
//! These are heard with a screen reader: short phrases, one idea per line, no tables or columns
//! aligned with spaces.

use std::io::ErrorKind;

use domain::{PreferenceKey, TextFormattingKey, VoiceKey, WebKey};

use crate::language::SessionLanguage;

/// Help for `blindtext config`.
pub const HELP_CONFIG: &str =
    "lee y cambia las preferencias del lector, guardadas en ~/.config/blindtext/config.toml.";

/// Help for `blindtext config ver`.
pub const HELP_CONFIG_SEE: &str =
    "dice cada clave con su valor efectivo y si sale del archivo o es el valor por omisión.";

/// Help for `blindtext config poner`.
pub const HELP_CONFIG_PUT: &str = "valida el valor y lo guarda en el archivo, sin tocar el resto. el lector lo toma al reiniciar el servicio.";

/// Help for `blindtext config lista`.
pub const HELP_CONFIG_LIST: &str = "dice cada clave, qué valores admite y su valor por omisión.";

/// Help for the CLAVE argument of `config poner`.
pub const HELP_KEY: &str = "la clave, por ejemplo pausa-maxima-ms.";

/// Help for the VALOR argument of `config poner`.
pub const HELP_VALUE: &str = "el valor nuevo, por ejemplo 80.";

/// Localized output for the preferences file and commands.
#[derive(Clone, Copy, Debug)]
pub struct ConfigMessages(SessionLanguage);

impl ConfigMessages {
    #[must_use]
    pub const fn new(language: SessionLanguage) -> Self {
        Self(language)
    }

    #[must_use]
    pub const fn restart_instruction(self) -> &'static str {
        self.0.text(
            "Para que el lector lo use, reiniciá el servicio con: systemctl --user restart blindtext",
            "To use the new setting, run systemctl --user restart blindtext.",
        )
    }

    #[must_use]
    pub const fn missing_file(self) -> &'static str {
        self.0.text(
            "El archivo todavía no existe. Todo está por omisión.",
            "The file does not exist yet. All settings use their default values.",
        )
    }

    #[must_use]
    pub const fn missing_path(self) -> &'static str {
        self.0.text(
            "No sé dónde está la configuración: faltan las variables HOME y XDG_CONFIG_HOME.",
            "Set HOME or XDG_CONFIG_HOME so BlindText can find the preferences file.",
        )
    }

    #[must_use]
    pub fn file(self, path: &str) -> String {
        format!("{}: {path}", self.0.text("Archivo", "File"))
    }

    #[must_use]
    pub fn file_value(self, key: &str, value: &str) -> String {
        match self.0 {
            SessionLanguage::Spanish => format!("{key} vale {value}, del archivo."),
            SessionLanguage::English => format!("{key} is {value}, from the file."),
        }
    }

    #[must_use]
    pub fn default_value(self, key: &str, value: &str) -> String {
        match self.0 {
            SessionLanguage::Spanish => format!("{key} vale {value}, por omisión."),
            SessionLanguage::English => format!("{key} is {value}, the default."),
        }
    }

    #[must_use]
    pub fn saved(self, name: &str, value: &str) -> String {
        match self.0 {
            SessionLanguage::Spanish => format!("Guardado: {name} vale {value}."),
            SessionLanguage::English => format!("Saved {name} as {value}."),
        }
    }
}

// Describe the two independent text formatting switches.
const fn formatting_description(key: TextFormattingKey) -> (&'static str, &'static str) {
    match key {
        TextFormattingKey::Indentation => (
            "Lee los espacios y tabuladores al entrar en una línea.",
            "Announce leading spaces and tabs when entering a line.",
        ),
        TextFormattingKey::ProgrammingProfile => (
            "Lee todos los signos y separa los identificadores en el editor de código.",
            "Speak all punctuation and split identifiers in the code editor.",
        ),
    }
}

// Describe the voice, its speed, the device that computes it and its output.
const fn voice_description(key: VoiceKey) -> (&'static str, &'static str) {
    match key {
        VoiceKey::Engine => (
            "Qué motor hace hablar al lector. eSpeak es la voz del sistema. Daniela es la voz neuronal de Piper. RHVoice usa la voz Mateo. También puede ser cualquiera que dejes en tu carpeta BlindText.",
            "Speech engine. eSpeak is the system voice. Daniela is Piper’s neural voice. RHVoice uses Mateo. It can also be any voice that you leave in your BlindText folder.",
        ),
        VoiceKey::Rate => (
            "Velocidad de la voz, en palabras por minuto. Daniela y RHVoice cambian en la misma proporción.",
            "Speed of the voice, in words per minute. Daniela and RHVoice change in the same proportion.",
        ),
        VoiceKey::DanielaDevice => (
            "Dónde se calcula la voz Daniela: el procesador, u OpenVINO en procesador, placa gráfica Intel o NPU. Si el dispositivo falla, sigue en el procesador.",
            "Where Daniela's voice is computed: the processor, or OpenVINO on the processor, an Intel graphics card or an NPU. If the device fails, it continues on the processor.",
        ),
        VoiceKey::OutputAwake => (
            "Si la salida de sonido sigue encendida cuando no hay voz. always la deja encendida y la primera palabra no espera. plugged-in la deja descansar solo con batería. never la deja descansar siempre. Descansa tras diez segundos de silencio y así gasta menos.",
            "Whether the sound output stays on without speech. always keeps it on, so the first word never waits. plugged-in lets it rest only on battery. never lets it rest with any power. It rests after ten seconds of silence and so uses less power.",
        ),
    }
}

// Describe the settings of the web pages.
const fn web_description(key: WebKey) -> (&'static str, &'static str) {
    match key {
        WebKey::SayAllOnLoad => (
            "Dice todo el documento al cargar una página.",
            "Read the whole document when a page loads.",
        ),
        WebKey::ModeNotice => (
            "Cómo avisa el lector que en una página web cambió el uso de las teclas, al entrar a un campo o salir de él: nada, un tono corto o las palabras modo foco y modo navegación.",
            "How the reader tells that the keys changed their use in a web page, when entering or leaving a field: nothing, a short tone, or the words focus mode and browse mode.",
        ),
    }
}

/// Localized descriptions and value rules for preference keys.
#[derive(Clone, Copy)]
pub struct SettingMessages(pub SessionLanguage);

impl SettingMessages {
    // Describe preference keys for the list command.
    const fn description(self, key: PreferenceKey) -> &'static str {
        let (spanish, english) = match key {
            PreferenceKey::PauseMaximum => (
                "Pausa máxima entre segmentos, en milisegundos. Acorta la pausa de cada coma sin tocar las pausas entre palabras.",
                "Maximum pause between segments, in milliseconds. Shortens pauses at commas and preserves pauses between words.",
            ),
            PreferenceKey::PauseFinal => (
                "Silencio que queda al final de cada frase, en milisegundos.",
                "Silence at the end of each utterance, in milliseconds.",
            ),
            PreferenceKey::Echo => (
                "Eco de lo que escribís en un campo de texto.",
                "Echo what you type in a text field.",
            ),
            PreferenceKey::TextFormatting(key) => formatting_description(key),
            PreferenceKey::FormatToTheNavigate => (
                "Dice cuando cambia el formato al mover el cursor.",
                "Announce formatting changes when moving the cursor.",
            ),
            PreferenceKey::AdaptiveTerminalOutput => (
                "Ajusta la agrupación de la terminal al ritmo de salida y prioriza el texto reciente cuando la voz queda atrás.",
                "Group terminal output by how fast it arrives, and favor recent text when speech falls behind.",
            ),
            PreferenceKey::Web(key) => web_description(key),
            PreferenceKey::ReaderKey => (
                "Tecla que hace de modificador del lector. Bloq Mayús es la de las portátiles; con ella el toque simple no cambia las mayúsculas.",
                "Screen reader modifier key. On laptops, one press of the Caps Lock modifier leaves capitalization as it was.",
            ),
            PreferenceKey::Capitals => (
                "Cómo se marca una letra mayúscula dicha sola: nada, un tono corto antes o la palabra mayúscula.",
                "How a capital letter spoken alone is marked: nothing, a short tone before it, or the word capital.",
            ),
            PreferenceKey::Speech(key) => voice_description(key),
        };
        self.0.text(spanish, english)
    }

    #[must_use]
    pub fn key_with_range(
        self,
        key: PreferenceKey,
        name: &str,
        range: (u64, u64),
        default: &str,
    ) -> String {
        let (min, max) = range;
        let description = self.description(key);
        match self.0 {
            SessionLanguage::Spanish => {
                format!("{name}. {description} De {min} a {max}. Por omisión {default}.")
            }
            SessionLanguage::English => {
                format!("{name}. {description} From {min} to {max}. Default {default}.")
            }
        }
    }

    #[must_use]
    pub fn key_with_names(
        self,
        key: PreferenceKey,
        name: &str,
        names: &[&str],
        default: &str,
    ) -> String {
        let description = self.description(key);
        let list = self.list_items(names);
        match self.0 {
            SessionLanguage::Spanish => {
                format!("{name}. {description} Puede ser {list}. Por omisión {default}.")
            }
            SessionLanguage::English => {
                format!("{name}. {description} Accepts {list}. Default {default}.")
            }
        }
    }

    #[must_use]
    pub fn range_rule(self, name: &str, min: u64, max: u64) -> String {
        match self.0 {
            SessionLanguage::Spanish => {
                format!("{name} tiene que ser un número entero de {min} a {max}")
            }
            SessionLanguage::English => format!("{name} must be an integer from {min} to {max}"),
        }
    }

    #[must_use]
    pub fn names_rule(self, name: &str, names: &[&str]) -> String {
        let list = self.list_items(names);
        format!("{name} {} {list}", self.0.text("tiene que ser", "must be"))
    }

    // Join the last alternative with a spoken conjunction.
    fn list_items(self, names: &[&str]) -> String {
        match names {
            [] => String::new(),
            [only] => (*only).to_owned(),
            [earlier @ .., last] => {
                format!("{} {} {last}", earlier.join(", "), self.0.text("o", "or"))
            }
        }
    }
}

/// Localized warnings and errors for configuration files.
#[derive(Clone, Copy)]
pub struct ConfigIssues(pub SessionLanguage);

impl ConfigIssues {
    #[must_use]
    pub fn invalid_value_warning(self, rule: &str) -> String {
        format!(
            "{rule}. {}",
            self.0
                .text("Se usa el valor por omisión.", "Using the default value.")
        )
    }

    #[must_use]
    pub fn syntax_warning(self, line: Option<usize>) -> String {
        format!(
            "{} {}",
            self.syntax_issue(line),
            self.0.text(
                "Se usan todos los valores por omisión.",
                "Using all default values."
            )
        )
    }

    #[must_use]
    pub fn unknown_key_warning(self, name: &str) -> String {
        match self.0 {
            SessionLanguage::Spanish => format!(
                "La clave {name} no existe y se ignora. Las claves salen con: blindtext config lista"
            ),
            SessionLanguage::English => format!(
                "Ignoring unknown key {name}. Run blindtext config list to see supported keys."
            ),
        }
    }

    #[must_use]
    pub fn read_warning(self, error: ErrorKind) -> String {
        format!(
            "{} {}",
            self.read_issue(error),
            self.0.text(
                "Se usan los valores por omisión.",
                "Using the default values."
            )
        )
    }

    #[must_use]
    pub fn unknown_key(self, name: &str) -> String {
        match self.0 {
            SessionLanguage::Spanish => {
                format!("La clave {name} no existe. Las claves salen con: blindtext config lista")
            }
            SessionLanguage::English => {
                format!("Unknown key {name}. Run blindtext config list to see supported keys.")
            }
        }
    }

    #[must_use]
    pub fn rejected_value(self, rule: &str) -> String {
        format!("{rule}. {}", self.no_changes())
    }

    #[must_use]
    pub fn read_error(self, error: ErrorKind) -> String {
        format!("{} {}", self.read_issue(error), self.no_changes())
    }

    #[must_use]
    pub fn syntax_error(self, line: Option<usize>) -> String {
        format!(
            "{} {} {}",
            self.syntax_issue(line),
            self.0
                .text("Corregilo o borralo.", "Correct or remove the file."),
            self.no_changes()
        )
    }

    #[must_use]
    pub fn write_error(self, error: ErrorKind) -> String {
        format!(
            "{}: {}.",
            self.0
                .text("No se pudo guardar el archivo", "Could not save the file"),
            self.file_error(error)
        )
    }

    #[must_use]
    pub fn group_error(self, key: &str) -> String {
        let issue = match self.0 {
            SessionLanguage::Spanish => {
                format!("En el archivo, {key} es un grupo con sus propios valores.")
            }
            SessionLanguage::English => {
                format!("In the file, {key} is a group with values of its own.")
            }
        };
        format!("{issue} {}", self.no_changes())
    }

    // Describe a TOML parse failure with its line when available.
    fn syntax_issue(self, line: Option<usize>) -> String {
        match (self.0, line) {
            (SessionLanguage::Spanish, Some(line)) => {
                format!("El archivo tiene un error de formato en la línea {line}.")
            }
            (SessionLanguage::Spanish, None) => "El archivo tiene un error de formato.".to_owned(),
            (SessionLanguage::English, Some(line)) => {
                format!("The file has a formatting error on line {line}.")
            }
            (SessionLanguage::English, None) => "The file has a formatting error.".to_owned(),
        }
    }

    fn read_issue(self, error: ErrorKind) -> String {
        format!(
            "{}: {}.",
            self.0
                .text("No se pudo leer el archivo", "Could not read the file"),
            self.file_error(error)
        )
    }

    const fn no_changes(self) -> &'static str {
        self.0.text("No se cambió nada.", "No changes were saved.")
    }

    // Translate operating system errors without including filesystem contents.
    const fn file_error(self, error: ErrorKind) -> &'static str {
        let (spanish, english) = match error {
            ErrorKind::NotFound => ("no existe", "file not found"),
            ErrorKind::PermissionDenied => ("no hay permiso", "permission denied"),
            ErrorKind::IsADirectory => ("es una carpeta", "path is a directory"),
            ErrorKind::NotADirectory => (
                "una parte de la ruta no es una carpeta",
                "a part of the path is not a directory",
            ),
            ErrorKind::InvalidData => ("no es texto UTF-8", "invalid UTF-8"),
            ErrorKind::ReadOnlyFilesystem => {
                ("el disco es de solo lectura", "read-only filesystem")
            }
            ErrorKind::FileTooLarge => (
                "tiene más de 1 MiB y hay que acortarlo",
                "it has more than 1 MiB and has to be shortened",
            ),
            ErrorKind::StorageFull => ("el disco está lleno", "disk is full"),
            ErrorKind::WouldBlock => (
                "otro programa las está guardando",
                "another program is saving them",
            ),
            _ => ("falló el acceso al disco", "disk access failed"),
        };
        self.0.text(spanish, english)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_are_spoken_in_the_session_language() {
        let spanish = SettingMessages(SessionLanguage::Spanish);
        let english = SettingMessages(SessionLanguage::English);
        assert_eq!(spanish.list_items(&["a", "b", "c"]), "a, b o c");
        assert_eq!(spanish.list_items(&["a", "b"]), "a o b");
        assert_eq!(spanish.list_items(&["a"]), "a");
        assert_eq!(spanish.list_items(&[]), "");
        assert_eq!(english.list_items(&["a", "b", "c"]), "a, b or c");
    }

    #[test]
    fn outputs_use_one_phrase_per_setting_and_no_alignment() {
        let spanish = ConfigMessages::new(SessionLanguage::Spanish);
        let settings = SettingMessages(SessionLanguage::Spanish);
        let output = settings.key_with_range(
            PreferenceKey::PauseMaximum,
            "pausa-maxima-ms",
            (10, 2000),
            "60",
        );
        assert!(output.starts_with("pausa-maxima-ms. Pausa máxima"));
        assert!(output.ends_with("De 10 a 2000. Por omisión 60."));
        let output = settings.key_with_names(
            PreferenceKey::Echo,
            "eco",
            &["inmediato", "confirmado", "no"],
            "confirmado",
        );
        assert!(output.ends_with("Puede ser inmediato, confirmado o no. Por omisión confirmado."));
        for output in [
            HELP_CONFIG,
            spanish.restart_instruction(),
            spanish.missing_file(),
            spanish.missing_path(),
            &ConfigIssues(SessionLanguage::Spanish).syntax_warning(Some(3)),
            &spanish.file_value("eco", "no"),
        ] {
            assert!(!output.contains("  "), "{output}");
            assert!(!output.contains('\t'), "{output}");
        }
    }
}
