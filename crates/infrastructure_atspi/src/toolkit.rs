//! Selects AT-SPI compatibility rules from the declared toolkit.

use crate::batch::ModeToken;

/// Provider families with distinct AT-SPI behavior.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ToolkitAdapter {
    Gtk,
    Qt,
    Other,
    Unknown,
}

impl ToolkitAdapter {
    /// Classify the name returned by `Application.ToolkitName`.
    pub(crate) fn from_toolkit_name(toolkit: Option<&str>) -> Self {
        let Some(name) = toolkit else {
            return Self::Unknown;
        };
        let name = name.as_bytes();
        if name
            .get(..2)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"qt"))
        {
            Self::Qt
        } else if name
            .get(..3)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"gtk"))
        {
            Self::Gtk
        } else {
            Self::Other
        }
    }

    /// Use individual property calls for Qt and unlabelled providers.
    pub(crate) const fn property_mode(self) -> ModeToken {
        match self {
            Self::Gtk | Self::Other => ModeToken::GetAll,
            Self::Qt | Self::Unknown => ModeToken::PerProperties,
        }
    }
}
