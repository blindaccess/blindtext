//! Repeats a step that may never end by itself.

use std::io;
use std::time::{Duration, Instant};

/// The most that a device may take to have room.
pub(crate) const ROOM: Duration = Duration::from_secs(2);

/// Repeats a step until it says that it ended, by the time that the clock tells.
///
/// # Errors
/// `TimedOut` if the limit comes before, and the errors of the step.
pub(crate) fn retry_until<E: From<io::Error>>(
    now: impl Fn() -> Instant,
    limit: Instant,
    mut step: impl FnMut() -> Result<bool, E>,
) -> Result<(), E> {
    while !step()? {
        if now() >= limit {
            return Err(io::Error::from(io::ErrorKind::TimedOut).into());
        }
    }
    Ok(())
}

/// Empties what waits for a device, and lets it rest until it has room or the limit comes.
///
/// # Errors
/// `TimedOut` if it does not take everything in time, and the errors of the device.
#[cfg_attr(test, allow(dead_code))]
pub(crate) fn empty_in_time<D, E: From<io::Error>>(
    device: &mut D,
    room: Duration,
    empty: impl FnMut(&mut D) -> Result<bool, E>,
    wait: impl FnMut(&mut D, Instant) -> Result<(), E>,
) -> Result<(), E> {
    empty_by(Instant::now, device, room, empty, wait)
}

/// The same, by the time that the clock tells.
///
/// # Errors
/// Those of [`empty_in_time`].
pub(crate) fn empty_by<D, E: From<io::Error>>(
    now: impl Fn() -> Instant,
    device: &mut D,
    room: Duration,
    mut empty: impl FnMut(&mut D) -> Result<bool, E>,
    mut wait: impl FnMut(&mut D, Instant) -> Result<(), E>,
) -> Result<(), E> {
    let limit = now() + room;
    retry_until(now, limit, || {
        if empty(device)? {
            return Ok(true);
        }
        wait(device, limit)?;
        Ok(false)
    })
}
