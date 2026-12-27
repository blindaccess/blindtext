use std::fmt::{self, Display, Formatter};

/// Identity of a character from Daniela's audio package.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KeyClipCharacter {
    Letter(char),
    Digit(u8),
    Sign(char),
}

impl Display for KeyClipCharacter {
    fn fmt(&self, destination: &mut Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Letter(c) => write!(destination, "letra/U+{:04X}", u32::from(c)),
            Self::Digit(n) => write!(destination, "digito/{n}"),
            Self::Sign(c) => write!(destination, "signo/U+{:04X}", u32::from(c)),
        }
    }
}
