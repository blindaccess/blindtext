//! Where an object is with respect to the pages of a browser.

use crate::ObjectId;

/// Tells apart an object that is in no page from one whose page nobody can tell yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WebPlace {
    Inside(ObjectId),
    Outside,
    /// Something on the way up is not known, or may have changed.
    Unknown,
}
