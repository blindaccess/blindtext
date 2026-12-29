//! Reads the preferences file once at startup, outside the fast path.
//!
//! Nothing in the file can bring the reader down: a syntax error leaves all keys at their defaults;
//! an unknown key is ignored; an invalid value leaves its key at the default. Each case is recorded
//! as [`NoticeConfiguration`] so that whoever composes it can report it.

use std::io;
use std::path::Path;

use domain::{PreferenceKey, Preferences};
use toml_edit::DocumentMut;

use crate::preference_names::{key_by_name, key_name};
use crate::value_format::{line_of_error, value_from_toml};

/// Where the effective value of a key comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// From the file.
    FileRecord,
    /// The default value.
    PerOmission,
}

/// Whether the file was there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateFile {
    /// It does not exist: everything at default, without notices.
    Absent,
    /// It exists, whether or not it could be read.
    Present,
}

/// Something in the file that could not be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoticeConfiguration {
    /// The file exists but could not be read.
    NoRead(io::ErrorKind),
    /// The file is not valid TOML; all default values are used.
    Syntax { text_line: Option<usize> },
    /// A key (or table) that does not exist; it is ignored.
    KeyUnknown(String),
    /// The value does not work for the key; that key stays at its default.
    ValueInvalid(PreferenceKey),
}

/// The result of reading the file: always valid preferences, plus what could not be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreferencesRead {
    preferences: Preferences,
    of_file: Vec<PreferenceKey>,
    alerts: Vec<NoticeConfiguration>,
    current_status: StateFile,
}

impl PreferencesRead {
    /// No file: everything at default and without notices.
    #[must_use]
    pub fn per_omission() -> Self {
        Self {
            preferences: Preferences::default(),
            of_file: Vec::new(),
            alerts: Vec::new(),
            current_status: StateFile::Absent,
        }
    }

    /// The effective preferences.
    #[must_use]
    pub const fn preferences(&self) -> &Preferences {
        &self.preferences
    }

    /// Where the key's value comes from.
    #[must_use]
    pub fn origin_state(&self, keycode: PreferenceKey) -> Origin {
        if self.of_file.contains(&keycode) {
            Origin::FileRecord
        } else {
            Origin::PerOmission
        }
    }

    /// What could not be used, in file order.
    #[must_use]
    pub fn alerts(&self) -> &[NoticeConfiguration] {
        &self.alerts
    }

    /// Whether the file was there.
    #[must_use]
    pub const fn current_status(&self) -> StateFile {
        self.current_status
    }

    fn with_notice(notice: NoticeConfiguration) -> Self {
        Self {
            alerts: vec![notice],
            current_status: StateFile::Present,
            ..Self::per_omission()
        }
    }
}

/// Interprets the content of the file.
#[must_use]
pub fn extract_text(spoken_text: &str) -> PreferencesRead {
    let document_value = match spoken_text.parse::<DocumentMut>() {
        Ok(document_value) => document_value,
        Err(error) => {
            let text_line = line_of_error(spoken_text, &error);
            return PreferencesRead::with_notice(NoticeConfiguration::Syntax { text_line });
        }
    };
    let mut read_items = PreferencesRead {
        current_status: StateFile::Present,
        ..PreferencesRead::per_omission()
    };
    for (object_name, item) in document_value.as_table() {
        let Some(keycode) = key_by_name(object_name) else {
            let notice = NoticeConfiguration::KeyUnknown(object_name.to_owned());
            read_items.alerts.push(notice);
            continue;
        };
        let canonical = key_name(keycode);
        if object_name != canonical && document_value.contains_key(canonical) {
            continue;
        }
        match value_from_toml(keycode, item) {
            Ok(input_value) => {
                read_items.preferences.put(input_value);
                read_items.of_file.push(keycode);
            }
            Err(_) => read_items
                .alerts
                .push(NoticeConfiguration::ValueInvalid(keycode)),
        }
    }
    read_items
}

/// The longest settings file that is read, much more than one with every preference.
pub(crate) const LONGEST_FILE: u64 = 1024 * 1024;

// Read a settings file. A pipe or a device may never end, so only a regular file is opened.
pub(crate) fn read_bounded(path: &Path) -> io::Result<String> {
    let bytes = ffi_linux::read_regular(path, LONGEST_FILE)?;
    String::from_utf8(bytes).map_err(|_| io::ErrorKind::InvalidData.into())
}

/// Reads the file at `file_path`. If it does not exist, everything stays at default without notices.
#[must_use]
pub fn read_file(file_path: &Path) -> PreferencesRead {
    match read_bounded(file_path) {
        Ok(spoken_text) => extract_text(&spoken_text),
        Err(error) if error.kind() == io::ErrorKind::NotFound => PreferencesRead::per_omission(),
        Err(error) => PreferencesRead::with_notice(NoticeConfiguration::NoRead(error.kind())),
    }
}

#[cfg(test)]
mod test_suite {
    #![allow(clippy::unwrap_used)]

    use domain::{EchoMode, ReaderKey};

    use super::*;

    #[test]
    fn canonical_key_wins_regardless_of_file_order() {
        for source in [
            "pausa-maxima-ms = 80\nmaximum-pause-ms = 90\n",
            "maximum-pause-ms = 90\npausa-maxima-ms = 80\n",
        ] {
            let loaded = extract_text(source);
            assert_eq!(loaded.alerts(), []);
            assert_eq!(loaded.preferences().pause_maximum.ms(), 90);
        }
    }

    const ALL_KEYS: &str = r#"
pausa-maxima-ms = 80
eco = "inmediato"
pausa-final-ms = 20
tecla-lector = "bloqueo-mayusculas"
voz = "daniela"
velocidad = 375
daniela-device = "openvino-npu"
output-awake = "plugged-in"
sangria = "si"
programming-profile = "si"
formato-al-navegar = "si"
salida-terminal-adaptativa = "no"
decir-todo-al-cargar-pagina = "si"
mayusculas = "tono"
web-mode-notice = "nada"
"#;

    #[test]
    fn reads_all_keys() {
        let read_items = extract_text(ALL_KEYS);
        assert_eq!(read_items.alerts(), []);
        assert_eq!(read_items.preferences().pause_maximum.ms(), 80);
        assert_eq!(read_items.preferences().pause_final.ms(), 20);
        assert_eq!(read_items.preferences().reverberation, EchoMode::Immediate);
        assert_eq!(
            read_items.preferences().key_reader,
            ReaderKey::LockUppercase
        );
        assert_eq!(read_items.preferences().voice, domain::ReaderVoice::Daniela);
        assert_eq!(read_items.preferences().speech_rate.words_per_minute(), 375);
        assert_eq!(
            read_items.preferences().daniela_device,
            domain::InferenceDevice::OpenVinoNeural
        );
        assert_eq!(
            read_items.preferences().output_awake,
            domain::PolicyOutputAwake::PluggedIn
        );
        assert!(read_items.preferences().indentation);
        assert!(read_items.preferences().programming_profile);
        assert!(read_items.preferences().format_to_the_navigate);
        assert!(!read_items.preferences().adaptive_terminal_output);
        assert!(read_items.preferences().say_all_on_page_load);
        assert_eq!(
            read_items.preferences().capitals,
            domain::StyleUppercase::Tone
        );
        for keycode in PreferenceKey::ALL_FEMININE {
            assert_eq!(read_items.origin_state(keycode), Origin::FileRecord);
        }
    }

    // The notice of the web mode starts as a tone, and a wrong one leaves it like that.
    #[test]
    fn reads_the_notice_of_the_web_mode() {
        let notice = |text| extract_text(text).preferences().web_mode;
        assert_eq!(notice(""), domain::WebModeNotice::Tone);
        assert_eq!(
            notice("web-mode-notice = \"palabra\"\n"),
            domain::WebModeNotice::Word
        );
        assert_eq!(
            notice("web-mode-notice = \"nada\"\n"),
            domain::WebModeNotice::Nothing
        );
        assert_eq!(
            notice("web-mode-notice = \"pip\"\n"),
            domain::WebModeNotice::Tone
        );
    }

    #[test]
    fn unknown_reader_key_preserves_insert_and_notifies() {
        let read_items = extract_text("tecla-lector = \"caps\"\n");
        assert_eq!(
            read_items.alerts(),
            [NoticeConfiguration::ValueInvalid(PreferenceKey::ReaderKey)]
        );
        assert_eq!(read_items.preferences().key_reader, ReaderKey::Insert);
        assert_eq!(
            read_items.origin_state(PreferenceKey::ReaderKey),
            Origin::PerOmission
        );
    }

    #[test]
    fn missing_values_use_defaults() {
        let read_items = extract_text("# solo la pausa\npausa-maxima-ms = 40\n");
        assert_eq!(read_items.preferences().pause_maximum.ms(), 40);
        assert_eq!(
            read_items.preferences().reverberation,
            EchoMode::ConfirmedItem
        );
        assert_eq!(
            read_items.origin_state(PreferenceKey::Echo),
            Origin::PerOmission
        );
        assert_eq!(read_items.current_status(), StateFile::Present);
    }

    #[test]
    fn out_of_range_value_uses_default_for_that_key() {
        let read_items = extract_text("pausa-maxima-ms = 5\neco = \"no\"\n");
        assert_eq!(
            read_items.alerts(),
            [NoticeConfiguration::ValueInvalid(
                PreferenceKey::PauseMaximum
            )]
        );
        assert_eq!(read_items.preferences().pause_maximum.ms(), 60);
        assert_eq!(
            read_items.origin_state(PreferenceKey::PauseMaximum),
            Origin::PerOmission
        );
        assert_eq!(read_items.preferences().reverberation, EchoMode::No);
    }

    #[test]
    fn value_of_wrong_type_is_invalid() {
        let read_items = extract_text("pausa-maxima-ms = \"80\"\neco = 3\npausa-final-ms = -1\n");
        assert_eq!(read_items.alerts().len(), 3);
        assert_eq!(*read_items.preferences(), Preferences::default());
    }

    #[test]
    fn unknown_key_is_ignored_and_reported() {
        let read_items = extract_text("pausa-maxim = 80\n[volumen]\nritmo = 3\n");
        assert_eq!(
            read_items.alerts(),
            [
                NoticeConfiguration::KeyUnknown("pausa-maxim".to_owned()),
                NoticeConfiguration::KeyUnknown("volumen".to_owned()),
            ]
        );
        assert_eq!(*read_items.preferences(), Preferences::default());
    }

    #[test]
    fn invalid_file_defaults_everything_and_reports_line_number() {
        let read_items = extract_text("pausa-maxima-ms = 80\neco = inmediato\n");
        assert_eq!(
            read_items.alerts(),
            [NoticeConfiguration::Syntax { text_line: Some(2) }]
        );
        assert_eq!(*read_items.preferences(), Preferences::default());
        assert_eq!(
            read_items.origin_state(PreferenceKey::PauseMaximum),
            Origin::PerOmission
        );
    }

    #[test]
    fn duplicate_key_is_a_syntax_error() {
        let read_items = extract_text("pausa-maxima-ms = 80\npausa-maxima-ms = 90\n");
        assert!(matches!(
            read_items.alerts(),
            [NoticeConfiguration::Syntax { .. }]
        ));
    }

    #[test]
    fn without_file_uses_all_defaults_and_emits_no_notices() {
        let folder = tempfile::tempdir().unwrap();
        let file_path = folder.path().join("missing/config.toml");
        let read_items = read_file(&file_path);
        assert_eq!(read_items, PreferencesRead::per_omission());
        assert_eq!(read_items.current_status(), StateFile::Absent);
    }

    // Nobody writes in the pipe, so opening it would wait for ever.
    #[cfg(unix)]
    #[test]
    fn a_pipe_or_a_huge_file_is_reported_at_once() {
        let folder = tempfile::tempdir().unwrap();
        let (pipe, huge) = (folder.path().join("pipe"), folder.path().join("huge"));
        let made = std::process::Command::new("mkfifo").arg(&pipe).status();
        assert!(made.unwrap().success());
        let size = LONGEST_FILE + 1;
        std::fs::File::create(&huge).unwrap().set_len(size).unwrap();
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for path in [pipe, huge] {
                sender.send(read_file(&path).alerts().to_vec()).unwrap();
            }
        });
        for kind in [io::ErrorKind::InvalidInput, io::ErrorKind::FileTooLarge] {
            let alerts = receiver.recv_timeout(std::time::Duration::from_secs(5));
            assert_eq!(alerts.unwrap(), [NoticeConfiguration::NoRead(kind)]);
        }
    }

    #[test]
    fn directory_instead_of_file_is_reported() {
        let read_items = read_file(&std::env::temp_dir());
        assert!(matches!(
            read_items.alerts(),
            [NoticeConfiguration::NoRead(_)]
        ));
        assert_eq!(*read_items.preferences(), Preferences::default());
    }
}
