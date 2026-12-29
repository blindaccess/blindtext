//! What is asked to review a window or a page.

use domain::ObjectId;

/// How much of what is reviewed has come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateReview {
    InProgress,
    CompleteState,
    Partial,
    FailedAttempt,
}

/// What the review asks of the focus of an application.
#[derive(Clone, Copy)]
pub enum ReviewFocusCall {
    ReadCaret,
    GrabFocus,
    SetCaret(i32),
}

/// What the application answered to it.
pub enum ReviewFocusReply {
    Pending,
    Adjusted,
    Caret(usize),
    Unavailable,
}

/// A local jump may hit a boundary or need the provider's current tree.
pub enum IndexedJump {
    Unavailable,
    Boundary,
    Found(ObjectId),
}
