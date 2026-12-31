//! Unique names of the bus, copied without allocating.

use infrastructure_dbus::{ChangeOwner, ErrorResponse, validate_name_bus};

pub(super) const MAXIMUM_NAME: usize = 255;

/// Connection names are copied once, with no shared mutable strings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NameUniqueInline {
    pub(super) bytes: [u8; MAXIMUM_NAME],
    pub(super) sequence_length: usize,
}

impl NameUniqueInline {
    pub(super) fn new(object_name: &str) -> Result<Self, ErrorResponse> {
        if !object_name.starts_with(':')
            || object_name.len() > MAXIMUM_NAME
            || validate_name_bus(object_name.as_bytes()).is_err()
        {
            return Err(ErrorResponse::NameUniqueInvalid);
        }
        let mut outcome = Self {
            bytes: [0; MAXIMUM_NAME],
            sequence_length: object_name.len(),
        };
        outcome.bytes[..object_name.len()].copy_from_slice(object_name.as_bytes());
        Ok(outcome)
    }

    #[must_use]
    pub fn spoken_text(&self) -> &str {
        // new only copies validated utf8, and these fields are private.
        std::str::from_utf8(&self.bytes[..self.sequence_length]).unwrap_or_default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChangeOwnerInline {
    pub previous: Option<NameUniqueInline>,
    pub new_item: Option<NameUniqueInline>,
}

impl ChangeOwnerInline {
    pub(super) fn from(change_event: ChangeOwner<'_>) -> Result<Self, ErrorResponse> {
        let transform = |object_name: &str| {
            if object_name.is_empty() {
                Ok(None)
            } else {
                NameUniqueInline::new(object_name).map(Some)
            }
        };
        Ok(Self {
            previous: transform(change_event.owner_previous)?,
            new_item: transform(change_event.owner_new)?,
        })
    }
}
