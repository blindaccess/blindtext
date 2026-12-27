//! Text views over the input buffer, without copying.

use crate::faults::ErrorCable;

/// A `STRING` borrowed from the buffer. The UTF-8 is validated only if the text is requested.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct StringValue<'a> {
    bytes: &'a [u8],
}

impl<'a> StringValue<'a> {
    pub(crate) fn new_instance(bytes: &'a [u8]) -> Self {
        Self { bytes }
    }

    /// String built from an owned text, to assemble a message.
    #[must_use]
    pub fn of_text(spoken_text: &'a str) -> Self {
        Self::new_instance(spoken_text.as_bytes())
    }

    /// The raw bytes, unvalidated. Enough to compare against a known name.
    #[must_use]
    pub fn bytes(self) -> &'a [u8] {
        self.bytes
    }

    /// Validates and returns the text.
    ///
    /// # Errors
    /// [`ErrorCable::Utf8Invalido`] o [`ErrorCable::NulEnCadena`].
    pub fn spoken_text(self) -> Result<&'a str, ErrorCable> {
        let spoken_text =
            core::str::from_utf8(self.bytes).map_err(|error| ErrorCable::Utf8Invalid {
                valid_until: error.valid_up_to(),
            })?;
        if self.bytes.contains(&0) {
            return Err(ErrorCable::NulInString);
        }
        Ok(spoken_text)
    }
}

/// An object path already validated, borrowed from the buffer or from a constant.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct DirectoryPath<'a> {
    bytes: &'a [u8],
}

impl<'a> DirectoryPath<'a> {
    /// Validates `bytes` as an object path.
    ///
    /// # Errors
    /// [`ErrorCable::RutaInvalida`] if it does not meet the rule in the specification.
    pub fn new_instance(bytes: &'a [u8]) -> Result<Self, ErrorCable> {
        if is_path_validates(bytes) {
            Ok(Self { bytes })
        } else {
            Err(ErrorCable::PathInvalidates)
        }
    }

    /// The bytes of the path.
    #[must_use]
    pub fn bytes(self) -> &'a [u8] {
        self.bytes
    }

    /// the path as text.
    #[must_use]
    pub fn spoken_text(self) -> &'a str {
        // A valid path is pure ASCII, so the default value is never used.
        core::str::from_utf8(self.bytes).unwrap_or_default()
    }
}

fn is_path_validates(bytes: &[u8]) -> bool {
    match bytes.split_first() {
        Some((b'/', [])) => true,
        Some((b'/', remainder)) => remainder
            .split(|&byte| byte == b'/')
            .all(is_element_of_path),
        _ => false,
    }
}

fn is_element_of_path(element: &[u8]) -> bool {
    !element.is_empty()
        && element
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
}

#[cfg(test)]
mod test_suite {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn valid_text() {
        assert_eq!(
            StringValue::new_instance("ñandú".as_bytes()).spoken_text(),
            Ok("ñandú")
        );
    }

    #[test]
    fn strict_utf8_rejects_overlong_sequences_and_surrogates() {
        for invalid_value in [
            &[0xc0, 0x80][..],         // nul con secuencia larga de más
            &[0xed, 0xa0, 0x80],       // sustituto
            &[0xf4, 0x90, 0x80, 0x80], // por encima de U+10FFFF
            &[b'a', 0xe2, 0x82],       // cortada
        ] {
            assert!(matches!(
                StringValue::new_instance(invalid_value).spoken_text(),
                Err(ErrorCable::Utf8Invalid { .. })
            ));
        }
    }

    #[test]
    fn noncharacters_are_allowed() {
        let no_character = "\u{fdd0}\u{fffe}\u{10ffff}";
        assert_eq!(
            StringValue::new_instance(no_character.as_bytes()).spoken_text(),
            Ok(no_character)
        );
    }

    #[test]
    fn embedded_nul_is_detected_when_text_is_requested() {
        let string = StringValue::new_instance(b"a\0b");
        assert_eq!(string.bytes(), b"a\0b");
        assert_eq!(string.spoken_text(), Err(ErrorCable::NulInString));
    }

    #[test]
    fn valid_paths() {
        for file_path in [
            "/",
            "/a",
            "/org/a11y/atspi/accessible/root",
            "/A_b/0",
            "/org/a11y/atspi/null",
        ] {
            assert_eq!(
                DirectoryPath::new_instance(file_path.as_bytes())
                    .unwrap()
                    .spoken_text(),
                file_path
            );
        }
    }

    #[test]
    fn invalid_paths() {
        for file_path in [
            "", "a", "a/b", "//", "/a/", "/a//b", "/a-b", "/ñ", "/a b", "/a.b",
        ] {
            assert_eq!(
                DirectoryPath::new_instance(file_path.as_bytes()),
                Err(ErrorCable::PathInvalidates),
                "{file_path}"
            );
        }
    }

    proptest! {
        #[test]
        fn never_breaks_with_bytes_to_the_random(bytes in prop::collection::vec(any::<u8>(), 0..64)) {
            let _ = StringValue::new_instance(&bytes).spoken_text();
            let _ = DirectoryPath::new_instance(&bytes);
        }

        #[test]
        fn matches_with_the_validation_standard(bytes in prop::collection::vec(any::<u8>(), 0..64)) {
            let anticipated = String::from_utf8(bytes.clone()).is_ok() && !bytes.contains(&0);
            prop_assert_eq!(StringValue::new_instance(&bytes).spoken_text().is_ok(), anticipated);
        }
    }
}
