//! The notices that an application shows.

use domain::Role;

/// Identifies the root role of an accessible notice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AccessibleNotice {
    #[default]
    DesktopNotification,
    InformationBar,
    Alert,
    Popup,
    LegacyNotification,
}

impl AccessibleNotice {
    /// Keep role validation tied to the requested notice.
    #[must_use]
    pub const fn role(self) -> Role {
        match self {
            Self::DesktopNotification => Role::Notification,
            Self::InformationBar => Role::BarOfInformation,
            Self::Alert | Self::LegacyNotification => Role::Alert,
            Self::Popup => Role::Panel,
        }
    }
}
