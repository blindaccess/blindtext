use domain::{PreferenceValue, ReaderKey, StyleUppercase};

use crate::{ExecutorOrder, ExecutorProcess};

/// Explain why the selected Orca profile could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrcaImportError {
    InvalidProfile,
    MissingProfile,
    UnreadableSettings,
}

/// Read Orca preferences with equivalents in `BlindText`.
///
/// # Errors
/// Fails when the profile ID is invalid or `GSettings` cannot read the profile.
pub fn read_orca_preferences(profile: &str) -> Result<[PreferenceValue; 4], OrcaImportError> {
    if !valid_profile_id(profile) {
        return Err(OrcaImportError::InvalidProfile);
    }
    if profile != "default"
        && read_setting(profile, "ProfileMetadata", "metadata", "internal-name")? == "''"
    {
        return Err(OrcaImportError::MissingProfile);
    }
    Ok([
        PreferenceValue::ReaderKey(read_layout(profile)?),
        PreferenceValue::Capitals(read_capitals(profile)?),
        PreferenceValue::TextFormatting(
            domain::TextFormattingKey::Indentation,
            read_switch(profile, "Speech", "speech", "speak-indentation")?,
        ),
        PreferenceValue::Web(domain::WebValue::SayAllOnLoad(read_switch(
            profile,
            "Document",
            "document",
            "say-all-on-load",
        )?)),
    ])
}

// Accept a single Orca profile path component.
fn valid_profile_id(profile: &str) -> bool {
    !profile.is_empty()
        && profile.len() <= 128
        && !profile.starts_with('-')
        && !profile.ends_with('-')
        && profile
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

// Map the keyboard layout to the corresponding reader modifier.
fn read_layout(profile: &str) -> Result<ReaderKey, OrcaImportError> {
    match read_setting(profile, "Keybindings", "keybindings", "keyboard-layout")?.as_str() {
        "'desktop'" => Ok(ReaderKey::Insert),
        "'laptop'" => Ok(ReaderKey::LockUppercase),
        _ => Err(OrcaImportError::UnreadableSettings),
    }
}

// Map Orca capitalization markers to their speech equivalents.
fn read_capitals(profile: &str) -> Result<StyleUppercase, OrcaImportError> {
    match read_setting(profile, "Speech", "speech", "capitalization-style")?.as_str() {
        "'none'" => Ok(StyleUppercase::Nothing),
        "'spell'" => Ok(StyleUppercase::Word),
        "'icon'" => Ok(StyleUppercase::Tone),
        _ => Err(OrcaImportError::UnreadableSettings),
    }
}

// Decode a GSettings boolean.
fn read_switch(
    profile: &str,
    schema: &str,
    section: &str,
    key: &str,
) -> Result<bool, OrcaImportError> {
    match read_setting(profile, schema, section, key)?.as_str() {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(OrcaImportError::UnreadableSettings),
    }
}

// Read a single relocatable schema key without a shell.
fn read_setting(
    profile: &str,
    schema: &str,
    section: &str,
    key: &str,
) -> Result<String, OrcaImportError> {
    let location = format!("org.gnome.Orca.{schema}:/org/gnome/orca/{profile}/{section}/");
    let outcome = ExecutorProcess::default()
        .execute("gsettings", &["get", &location, key])
        .map_err(|_| OrcaImportError::UnreadableSettings)?;
    if !outcome.win {
        return Err(OrcaImportError::UnreadableSettings);
    }
    Ok(outcome.output_result.trim().to_owned())
}
