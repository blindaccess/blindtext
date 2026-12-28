//! Repeats a step that may never end by itself.

use std::io;
use std::time::Instant;

/// Repeats a step until it says that it ended.
///
/// # Errors
/// `TimedOut` if the limit comes before, and the errors of the step.
pub(crate) fn retry_until<E: From<io::Error>>(
    limit: Instant,
    mut step: impl FnMut() -> Result<bool, E>,
) -> Result<(), E> {
    while !step()? {
        if Instant::now() >= limit {
            return Err(io::Error::from(io::ErrorKind::TimedOut).into());
        }
    }
    Ok(())
}
