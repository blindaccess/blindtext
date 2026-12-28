//! The card of a voice or of a language of `RHVoice`, with one `key=value` in each line.

use std::path::Path;

/// More than any card has.
const LONGEST_CARD: u64 = 16 * 1024;

pub(super) struct InfoRhvoice {
    pub name: String,
    /// Only the voices have it.
    pub language: Option<String>,
}

impl InfoRhvoice {
    /// Reads a card. Without a name there is no voice.
    pub(super) fn read(path: &Path) -> Option<Self> {
        let bytes = ffi_linux::read_regular(path, LONGEST_CARD).ok()?;
        let text = String::from_utf8(bytes).ok()?;
        let value = |key: &str| {
            text.lines()
                .filter_map(|line| line.split_once('='))
                .find(|(name, _)| name.trim() == key)
                .map(|(_, value)| value.trim().to_owned())
                .filter(|value| !value.is_empty() && !value.contains(char::is_control))
        };
        Some(Self {
            name: value("name")?,
            language: value("language"),
        })
    }
}
