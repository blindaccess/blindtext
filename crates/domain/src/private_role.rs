//! Which roles keep the text of their object away from the voice.

use crate::Role;

impl Role {
    /// Whether the text of an object with this role must not be read: it is a password, or nobody
    /// knows what it is.
    #[must_use]
    pub const fn is_private(self) -> bool {
        matches!(
            self,
            Self::FieldOfPassword | Self::Invalid | Self::Unknown | Self::NoRecognized(_)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_password_and_an_unknown_object_are_private() {
        for (role, expected) in [
            (Role::FieldOfPassword, true),
            (Role::Invalid, true),
            (Role::Unknown, true),
            (Role::NoRecognized(500), true),
            (Role::Paragraph, false),
            (Role::Terminal, false),
        ] {
            assert_eq!(role.is_private(), expected, "{role:?}");
        }
    }
}
