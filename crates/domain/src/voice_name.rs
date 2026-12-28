//! The name of a voice that the user added.

/// A name that can be copied, so that a preference can carry it.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct VoiceName {
    bytes: [u8; Self::MAXIMUM],
    length: u8,
}

impl VoiceName {
    /// The longest name, in bytes.
    pub const MAXIMUM: usize = 63;

    /// Accepts a name that can be said and written in one line.
    #[must_use]
    pub fn new(name: &str) -> Option<Self> {
        let length = u8::try_from(name.len()).ok()?;
        if name.is_empty()
            || name.len() > Self::MAXIMUM
            || name.trim() != name
            || name.contains(char::is_control)
        {
            return None;
        }
        let mut bytes = [0; Self::MAXIMUM];
        bytes[..name.len()].copy_from_slice(name.as_bytes());
        Some(Self { bytes, length })
    }

    /// The beginning of a name that does not fit, to tell it from the others.
    #[must_use]
    pub fn cut(name: &str) -> Self {
        let clean: String = name.chars().filter(|it| !it.is_control()).collect();
        let end = clean.floor_char_boundary(Self::MAXIMUM);
        Self::new(clean[..end].trim()).unwrap_or(Self {
            bytes: [b'?'; Self::MAXIMUM],
            length: 1,
        })
    }

    #[must_use]
    pub fn as_text(&self) -> &str {
        // the bytes come from a text and are never changed
        str::from_utf8(&self.bytes[..usize::from(self.length)]).unwrap_or_default()
    }
}

impl std::fmt::Debug for VoiceName {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "VoiceName({:?})", self.as_text())
    }
}

#[cfg(test)]
mod test_suite {
    use super::VoiceName;

    // A name comes back as it was, and what cannot be a name is refused.
    #[test]
    fn a_name_keeps_its_text() {
        for name in ["davefx", "sharvard F", "Letícia-F123", &"a".repeat(63)] {
            assert_eq!(
                VoiceName::new(name).map(|name| name.as_text().to_owned()),
                Some(name.to_owned())
            );
        }
        for name in ["", " mateo", "mateo ", "ma\nteo", &"a".repeat(64)] {
            assert_eq!(VoiceName::new(name), None, "{name:?}");
        }
        for (name, cut) in [
            ("a".repeat(64), "a".repeat(63)),
            (format!("{}ñ", "a".repeat(62)), "a".repeat(62)),
            (" ma\nteo ".to_owned(), "mateo".to_owned()),
            (" ".to_owned(), "?".to_owned()),
        ] {
            assert_eq!(VoiceName::cut(&name).as_text(), cut);
        }
    }
}
