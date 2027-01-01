//! What is asked about the object that has the focus.

use std::time::Duration;

/// How a focus batch that does not block is going.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateBatchFocus {
    /// There are still requests in flight or rounds to open.
    InProgress,
    /// The batch finished: what the mirror has is what there is.
    Completed(ResultBatch),
}

/// What happened in a focus batch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ResultBatch {
    /// Request rounds made, each one a round trip.
    pub round_trips: usize,
    pub requests: usize,
    pub replies_received: usize,
    pub expired_items: usize,
    pub faults: usize,
    /// Answers that brought no data: an error of the application, or something that is not what was asked.
    pub rejected_items: usize,
    /// Objects that were asked for something.
    pub objects: usize,
    /// The deadline expired: the mirror has what arrived and nothing more.
    pub deadline_elapsed: bool,
    /// The application answered, and the object has more ancestors than the rounds of one batch.
    pub too_deep: bool,
    /// The walk up reached a window or the root.
    pub complete_item: bool,
    pub duration: Duration,
}

/// Result of the recovered-focus confirmation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateFocusRescued {
    InProgress,
    ConfirmedItem,
    /// The object says that it does not have the focus.
    Discarded,
    /// Nobody knows, because the application gave no answer.
    Unanswered,
}
