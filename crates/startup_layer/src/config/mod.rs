//! the preferences file in the binary (decision 0062): what the reader reads at startup and the
//! commands `blindtext config show`, `put` and `listing` (f31.005).
//!
//! all of this runs before the reader is mounted or in a separate command: nothing goes through the
//! fast path.

mod call_arguments;
mod orca_import;
pub mod texts;

use std::error::Error;
use std::fmt;
use std::io::{self, Write as _};
use std::path::Path;

use domain::{PreferenceKey, PreferenceValue, ReaderVoice, VoiceValue};
use infrastructure_config::{
    ErrorWriting, PreferencesRead, StateFile, key_by_name, key_name, path_of_environment,
    put_in_file, read_file, text_value, value_from_text,
};
use messages::{
    configuration::{ConfigIssues, ConfigMessages},
    language::SessionLanguage,
};

use crate::voice_places;

pub use call_arguments::{ConfigCommand, SetPreferenceArgs};

/// reads the file for the reader. each notice goes to standard error, which with the `systemd
/// --user` service ends up in its journal; the reader continues with the default values.
#[must_use]
pub fn read_for_reader(language: SessionLanguage) -> PreferencesRead {
    let Some(file_path) = path_of_environment() else {
        return PreferencesRead::per_omission();
    };
    let read_items = read_file(&file_path);
    for notice in read_items.alerts() {
        // what cannot be written does not stop the reader
        let _ = writeln!(std::io::stderr(), "{}", texts::warning(language, notice));
    }
    read_items
}

// Keep the cause of a configuration error with the language selected by the command.
#[derive(Debug)]
struct ConfigError(SessionLanguage, ConfigFault);

#[derive(Debug)]
enum ConfigFault {
    MissingPath,
    UnknownKey(String),
    InvalidValue(PreferenceKey),
    /// Why the voice cannot be chosen, as a phrase.
    Voice(String),
    File(ErrorWriting),
    Orca(infrastructure_system::OrcaImportError),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let messages = ConfigIssues(self.0);
        let text = match &self.1 {
            ConfigFault::MissingPath => {
                return f.write_str(ConfigMessages::new(self.0).missing_path());
            }
            ConfigFault::UnknownKey(name) => messages.unknown_key(name),
            ConfigFault::Voice(text) => return f.write_str(text),
            ConfigFault::InvalidValue(key) => messages.rejected_value(&texts::rule(self.0, *key)),
            ConfigFault::File(ErrorWriting::Reading(error)) => messages.read_error(*error),
            ConfigFault::File(ErrorWriting::Syntax { text_line }) => {
                messages.syntax_error(*text_line)
            }
            ConfigFault::File(ErrorWriting::Writing(error)) => messages.write_error(*error),
            ConfigFault::File(ErrorWriting::Group { key }) => messages.group_error(key),
            ConfigFault::Orca(error) => {
                return f.write_str(orca_import::error_message(*error, self.0));
            }
        };
        f.write_str(&text)
    }
}

impl Error for ConfigError {}

/// Runs `blindtext config`.
///
/// # Errors
/// [`ConfigError`] if the key or the value is not usable or could not be saved; fails when writing
/// to the terminal.
pub fn run(action_event: &ConfigCommand, language: SessionLanguage) -> Result<(), Box<dyn Error>> {
    let mut output_result = io::stdout().lock();
    match action_event {
        ConfigCommand::See => show(&mut output_result, language)?,
        ConfigCommand::List => {
            for keycode in PreferenceKey::ALL_FEMININE {
                writeln!(output_result, "{}", texts::list_line(language, keycode))?;
            }
        }
        ConfigCommand::Put(call_arguments) => set(&mut output_result, call_arguments, language)?,
        ConfigCommand::ImportOrca { profile } => {
            orca_import::run(&mut output_result, profile, language)?;
        }
    }
    Ok(())
}

fn show(
    output_result: &mut dyn io::Write,
    language: SessionLanguage,
) -> Result<(), Box<dyn Error>> {
    show_at(output_result, path_of_environment().as_deref(), language)
}

// Say the values of the file, whose state is only told when its path is known.
fn show_at(
    output_result: &mut dyn io::Write,
    path: Option<&Path>,
    language: SessionLanguage,
) -> Result<(), Box<dyn Error>> {
    let messages = ConfigMessages::new(language);
    let read_items = if let Some(file_path) = path {
        writeln!(
            output_result,
            "{}",
            messages.file(&file_path.to_string_lossy())
        )?;
        let read_items = read_file(file_path);
        write_file_status(output_result, &read_items, messages)?;
        read_items
    } else {
        writeln!(output_result, "{}", messages.missing_path())?;
        PreferencesRead::per_omission()
    };
    for keycode in PreferenceKey::ALL_FEMININE {
        writeln!(
            output_result,
            "{}",
            texts::show_line(language, &read_items, keycode)
        )?;
    }
    write_warnings(output_result, &read_items, language)
}

fn write_file_status(
    output_result: &mut dyn io::Write,
    read_items: &PreferencesRead,
    messages: ConfigMessages,
) -> io::Result<()> {
    match read_items.current_status() {
        StateFile::Absent => writeln!(output_result, "{}", messages.missing_file()),
        StateFile::Present => Ok(()),
    }
}

fn write_warnings(
    output_result: &mut dyn io::Write,
    read_items: &PreferencesRead,
    language: SessionLanguage,
) -> Result<(), Box<dyn Error>> {
    for notice in read_items.alerts() {
        writeln!(output_result, "{}", texts::warning(language, notice))?;
    }
    Ok(())
}

fn set(
    output_result: &mut dyn io::Write,
    call_arguments: &SetPreferenceArgs,
    language: SessionLanguage,
) -> Result<(), Box<dyn Error>> {
    let file_path = path_of_environment().ok_or(ConfigError(language, ConfigFault::MissingPath))?;
    set_at(output_result, &file_path, call_arguments, language)
}

/// validates, saves, confirms and warns about whatever else the file has that cannot be used.
fn set_at(
    output_result: &mut dyn io::Write,
    file_path: &Path,
    call_arguments: &SetPreferenceArgs,
    language: SessionLanguage,
) -> Result<(), Box<dyn Error>> {
    let keycode = key_by_name(&call_arguments.keycode).ok_or_else(|| {
        ConfigError(
            language,
            ConfigFault::UnknownKey(call_arguments.keycode.clone()),
        )
    })?;
    let preference = value_from_text(keycode, &call_arguments.input_value)
        .map_err(|_| ConfigError(language, ConfigFault::InvalidValue(keycode)))?;
    let preference = check_voice(preference, language)
        .map_err(|text| ConfigError(language, ConfigFault::Voice(text)))?;
    put_in_file(file_path, preference)
        .map_err(|error| ConfigError(language, ConfigFault::File(error)))?;
    let messages = ConfigMessages::new(language);
    let object_name = key_name(keycode);
    writeln!(
        output_result,
        "{}",
        messages.saved(object_name, &text_value(preference))
    )?;
    writeln!(output_result, "{}", messages.restart_instruction())?;
    write_warnings(output_result, &read_file(file_path), language)
}

// A voice that the user added has to be there, and takes the name of its files.
fn check_voice(
    value: PreferenceValue,
    language: SessionLanguage,
) -> Result<PreferenceValue, String> {
    let PreferenceValue::Speech(VoiceValue::Engine(ReaderVoice::Installed(name))) = value else {
        return Ok(value);
    };
    let name =
        application_layer::voice_choice::check_name(&name, &voice_places::shelf(), language)?;
    let voice = ReaderVoice::Installed(name);
    Ok(PreferenceValue::Speech(VoiceValue::Engine(voice)))
}

#[cfg(test)]
mod test_suite {
    #![allow(clippy::unwrap_used)]

    use super::*;

    const SPANISH: SessionLanguage = SessionLanguage::Spanish;
    const ENGLISH: SessionLanguage = SessionLanguage::English;

    fn call_arguments(keycode: &str, value: &str) -> SetPreferenceArgs {
        SetPreferenceArgs {
            keycode: keycode.to_owned(),
            input_value: value.to_owned(),
        }
    }

    #[test]
    fn setting_is_saved_and_reports_restart_requirement() {
        let folder = tempfile::tempdir().unwrap();
        let file_path = folder.path().join("config.toml");
        let mut output_result = Vec::new();
        set_at(
            &mut output_result,
            &file_path,
            &call_arguments("pausa-maxima-ms", "80"),
            SPANISH,
        )
        .unwrap();
        let said = String::from_utf8(output_result).unwrap();
        assert_eq!(
            said,
            format!(
                "Guardado: maximum-pause-ms vale 80.\n{}\n",
                ConfigMessages::new(SPANISH).restart_instruction()
            )
        );
        assert_eq!(
            std::fs::read_to_string(&file_path).unwrap(),
            "maximum-pause-ms = 80\n"
        );
    }

    #[test]
    fn set_rejects_without_touching_file() {
        let folder = tempfile::tempdir().unwrap();
        let file_path = folder.path().join("config.toml");
        std::fs::write(&file_path, "eco = \"no\"\n").unwrap();
        let mut output_result = Vec::new();
        let error = set_at(
            &mut output_result,
            &file_path,
            &call_arguments("pausa-maxima-ms", "5"),
            SPANISH,
        )
        .unwrap_err();
        assert_eq!(
            error.to_string(),
            "maximum-pause-ms tiene que ser un número entero de 10 a 2000. No se cambió nada."
        );
        let error = set_at(
            &mut output_result,
            &file_path,
            &call_arguments("pausa", "80"),
            SPANISH,
        )
        .unwrap_err();
        assert!(error.to_string().starts_with("La clave pausa no existe."));
        assert_eq!(
            std::fs::read_to_string(&file_path).unwrap(),
            "eco = \"no\"\n"
        );
        assert_eq!(output_result, Vec::<u8>::new());
    }

    #[test]
    fn english_set_localizes_success_and_failure() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config.toml");
        let mut output = Vec::new();
        set_at(
            &mut output,
            &path,
            &call_arguments("maximum-pause-ms", "80"),
            ENGLISH,
        )
        .unwrap();
        let line = String::from_utf8(output).unwrap();
        assert!(line.starts_with("Saved maximum-pause-ms as 80.\n"));
        let mut output = Vec::new();
        let error = set_at(
            &mut output,
            &path,
            &call_arguments("maximum-pause-ms", "5"),
            ENGLISH,
        )
        .unwrap_err();
        assert_eq!(
            error.to_string(),
            "maximum-pause-ms must be an integer from 10 to 2000. No changes were saved."
        );
        assert_eq!(output, Vec::<u8>::new());
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "maximum-pause-ms = 80\n"
        );
    }

    #[test]
    fn show_without_a_path_does_not_call_the_file_absent() {
        let mut output = Vec::new();
        show_at(&mut output, None, ENGLISH).unwrap();
        let text = String::from_utf8(output).unwrap();
        let messages = ConfigMessages::new(ENGLISH);
        assert!(text.starts_with(messages.missing_path()), "{text}");
        assert!(!text.contains(messages.missing_file()), "{text}");
    }

    #[test]
    fn set_notifies_which_values_file_cannot_use() {
        let folder = tempfile::tempdir().unwrap();
        let file_path = folder.path().join("config.toml");
        std::fs::write(&file_path, "volumen = 3\n").unwrap();
        let mut output_result = Vec::new();
        set_at(
            &mut output_result,
            &file_path,
            &call_arguments("eco", "inmediato"),
            SPANISH,
        )
        .unwrap();
        let said = String::from_utf8(output_result).unwrap();
        assert!(said.ends_with(&format!(
            "{}\n",
            ConfigIssues(SPANISH).unknown_key_warning("volumen")
        )));
    }
}
