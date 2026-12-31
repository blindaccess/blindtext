//! Checks of a request before it goes to the loop.

use std::time::{Duration, Instant};

use crate::event_loop::ErrorLoop;
use crate::faults::ErrorCable;

/// When a request expires; without a deadline, never.
pub(super) fn expiry_of(deadline: Option<Duration>) -> Result<Option<Instant>, ErrorLoop> {
    deadline
        .map(|deadline| {
            Instant::now()
                .checked_add(deadline)
                .ok_or(ErrorLoop::TimeoutInvalid)
        })
        .transpose()
}

/// Checks that what the author says it wrote is inside its buffer.
pub(super) fn written_length(
    outcome: Result<usize, ErrorCable>,
    buffer_data: &[u8],
) -> Result<usize, ErrorLoop> {
    match outcome {
        Ok(length) if length <= buffer_data.len() => Ok(length),
        Ok(_) | Err(ErrorCable::BufferInsufficient { .. }) => Err(ErrorLoop::CallLarge),
        Err(error) => Err(ErrorLoop::Cable(error)),
    }
}
