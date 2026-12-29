//! How an application names one of its objects.

use std::fmt::{self, Write as _};

use crate::TextFixed;

const ADDRESS_BYTES: usize = 256;

/// Reference to an accessible object: the application that has it and its path there. It is read from
/// a message, without a single question to the application.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReferenceObject<'a> {
    /// Unique name of the application.
    pub sender: &'a str,
    /// Path of the object within the application.
    pub file_path: &'a str,
}

impl fmt::Display for ReferenceObject<'_> {
    fn fmt(&self, value_format: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(value_format, "{}{}", self.sender, self.file_path)
    }
}

/// Own copy of a reference, to keep it longer than its message.
#[derive(Clone, Copy, Debug)]
pub struct ObjectAddress {
    sender: TextFixed<ADDRESS_BYTES>,
    path: TextFixed<ADDRESS_BYTES>,
}

impl ObjectAddress {
    /// Copies a whole reference. A cut one names nothing, so there is none.
    #[must_use]
    pub fn from_reference(reference: ReferenceObject<'_>) -> Option<Self> {
        let mut address = Self {
            sender: TextFixed::new(),
            path: TextFixed::new(),
        };
        address.sender.write_str(reference.sender).ok()?;
        address.path.write_str(reference.file_path).ok()?;
        (!address.sender.trimmed() && !address.path.trimmed()).then_some(address)
    }

    /// Lends the reference.
    #[must_use]
    pub fn as_reference(&self) -> ReferenceObject<'_> {
        ReferenceObject {
            sender: self.sender.as_str(),
            file_path: self.path.as_str(),
        }
    }
}

impl PartialEq for ObjectAddress {
    // Two buffers with the same text can have other bytes after it.
    fn eq(&self, other: &Self) -> bool {
        self.as_reference() == other.as_reference()
    }
}

impl Eq for ObjectAddress {}

#[cfg(test)]
mod test_suite {
    use super::*;

    // A path that does not fit would name another object.
    #[test]
    fn a_cut_reference_is_not_kept() {
        let path = "/long".repeat(60);
        let reference = |file_path| ReferenceObject {
            sender: ":1.7",
            file_path,
        };
        assert!(ObjectAddress::from_reference(reference(&path)).is_none());
        let whole = ObjectAddress::from_reference(reference("/short")).unwrap();
        assert_eq!(whole.as_reference(), reference("/short"));
        assert_eq!(whole.as_reference().to_string(), ":1.7/short");
    }
}
