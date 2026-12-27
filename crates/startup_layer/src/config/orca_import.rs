use std::error::Error;
use std::io;

use infrastructure_config::{
    key_name, path_of_environment, put_values_in_file, read_file, text_value,
};
use infrastructure_system::{OrcaImportError, read_orca_preferences};
use messages::{configuration::ConfigMessages, language::SessionLanguage, orca_import};

use super::{ConfigError, ConfigFault, write_warnings};

// Read the profile, save its values together and announce the result.
pub(super) fn run(
    output: &mut dyn io::Write,
    profile: &str,
    language: SessionLanguage,
) -> Result<(), Box<dyn Error>> {
    let path = path_of_environment().ok_or(ConfigError(language, ConfigFault::MissingPath))?;
    let values = read_orca_preferences(profile)
        .map_err(|error| ConfigError(language, ConfigFault::Orca(error)))?;
    put_values_in_file(&path, &values)
        .map_err(|error| ConfigError(language, ConfigFault::File(error)))?;
    let messages = ConfigMessages::new(language);
    for value in values {
        writeln!(
            output,
            "{}",
            messages.saved(key_name(value.keycode()), &text_value(value))
        )?;
    }
    writeln!(output, "{}", messages.restart_instruction())?;
    write_warnings(output, &read_file(&path), language)
}

// Translate each settings read failure for the command output.
pub(super) const fn error_message(
    error: OrcaImportError,
    language: SessionLanguage,
) -> &'static str {
    match error {
        OrcaImportError::InvalidProfile => orca_import::invalid_profile(language),
        OrcaImportError::MissingProfile => orca_import::missing_profile(language),
        OrcaImportError::UnreadableSettings => orca_import::unreadable_settings(language),
    }
}
