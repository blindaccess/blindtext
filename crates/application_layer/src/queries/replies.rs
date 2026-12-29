//! How a question to an application goes.

use accessible_mirror::ErrorMirror;

/// A question that is asked without waiting, and looked at later.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply<T = ()> {
    /// The application has not answered yet.
    Pending,
    /// It answered. What does not come here is in the storage of the question.
    Ready(T),
    /// It gave no answer, or one that cannot be used.
    Unavailable,
}

/// A question about another object, whose address is written apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Search {
    Pending,
    Found,
    /// The application answered that there is none.
    Nothing,
    /// Nobody knows, because there was no answer that can be used.
    Unavailable,
}

/// Why a question could not be asked, or its answer looked for.
#[derive(Debug, thiserror::Error)]
pub enum QueryRefusal {
    /// Too many questions wait for their answer. This one may be asked again.
    #[error("query.no_room")]
    NoRoom,
    /// The application does not answer, and it is left alone for a while.
    #[error("query.omitted")]
    Omitted,
    /// Nobody knows this application, which may have just come or gone.
    #[error("query.unknown_application")]
    UnknownApplication,
    /// It names a place or an object that the application cannot have.
    #[error("query.impossible")]
    Impossible,
    /// The question does not reach the application.
    #[error(transparent)]
    Failed(Box<dyn std::error::Error + Send + Sync>),
}

impl From<ErrorMirror> for QueryRefusal {
    fn from(error: ErrorMirror) -> Self {
        match error {
            ErrorMirror::ApplicationUnknown => Self::UnknownApplication,
            other => Self::Failed(Box::new(other)),
        }
    }
}

impl QueryRefusal {
    /// Whether the question may be asked again, because only the room was missing.
    #[must_use]
    pub const fn lacks_room(&self) -> bool {
        matches!(self, Self::NoRoom)
    }
}
