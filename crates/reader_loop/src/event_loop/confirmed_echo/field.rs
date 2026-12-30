//! What the reader knows of the field where a letter is typed.

use accessible_mirror::{Mirror, ViewObject, navigation_target::in_password};
use domain::{Role, object_current};

use crate::event_loop::{ReaderLoop, reverberation::allows_echo};

/// Whether the letters of the focus can be said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in super::super) enum Field {
    /// Editable, with a known public role.
    Open,
    /// The reader still asks what it is.
    Unknown,
    /// Known and public, but nothing is written in it.
    Elsewhere,
    /// Its letters are never kept: a terminal, or something that may be secret.
    Closed,
    Password,
}

impl Field {
    // Read what the mirror has of the focus and of what it is in.
    pub(in super::super) fn of_view(mirror: &Mirror, view: Option<&ViewObject<'_>>) -> Self {
        let Some(view) = view else {
            return Self::Unknown;
        };
        if in_password(mirror, view.id) {
            return Self::Password;
        }
        let object = view.as_domain();
        match object.role {
            Role::Invalid => Self::Unknown,
            Role::Terminal => Self::Closed,
            role if role.is_private() || !object_current(view.states) => Self::Closed,
            _ if allows_echo(object) => Self::Open,
            _ => Self::Elsewhere,
        }
    }

    /// Whether its keys can wait for their letter. One typed elsewhere may be for a field that the
    /// application is still opening.
    pub(in super::super) const fn keeps_key(self) -> bool {
        matches!(self, Self::Open | Self::Unknown | Self::Elsewhere)
    }

    /// Whether its keys may write in the next focus: only where nothing could be secret.
    pub(in super::super) const fn lets_key_travel(self) -> bool {
        matches!(self, Self::Open | Self::Elsewhere)
    }

    /// Whether what is written in it is kept, at least until the reader knows it.
    pub(in super::super) const fn keeps_insertion(self) -> bool {
        matches!(self, Self::Open | Self::Unknown)
    }
}

impl ReaderLoop {
    // Tell what is known of the focus.
    pub(in super::super) fn field_of_echo(&self) -> Field {
        let mirror = self.live.service_ref().mirror();
        let view = mirror
            .id_of(self.bus.as_str(), self.file_path.as_str())
            .and_then(|id| mirror.accessible_object(id));
        Field::of_view(mirror, view.as_ref())
    }
}
