//! Monotonic one-shot `timerfd`, to arm the nearest deadline.

use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::time::Duration;

use rustix::io::Errno;
use rustix::time::{
    Itimerspec, TimerfdClockId, TimerfdFlags, TimerfdTimerFlags, Timespec, timerfd_create,
    timerfd_settime,
};

/// a single shared clock: it is armed at the nearest deadline and re-armed when it changes.
///
/// the descriptor is non-blocking and is waited on with `epoll` or `poll` like any other.
#[derive(Debug)]
pub struct ClockTimeout {
    descriptor: OwnedFd,
}

impl ClockTimeout {
    /// creates the clock, disarmed.
    ///
    /// # Errors
    /// system errors when creating the `timerfd`.
    pub fn new_item() -> rustix::io::Result<Self> {
        let descriptor = timerfd_create(
            TimerfdClockId::Monotonic,
            TimerfdFlags::NONBLOCK | TimerfdFlags::CLOEXEC,
        )?;
        Ok(Self { descriptor })
    }

    /// arms the clock for within `restante`, replacing the previous deadline, or disarms it with
    /// `None`. a zero deadline fires immediately: zero would disarm the clock.
    ///
    /// # Errors
    /// system errors.
    pub fn assemble(&self, remaining: Option<Duration>) -> rustix::io::Result<()> {
        let input_value = match remaining {
            None => a_timespec(Duration::ZERO),
            Some(remaining) => a_timespec(remaining.max(Duration::from_nanos(1))),
        };
        let new_item = Itimerspec {
            it_interval: a_timespec(Duration::ZERO),
            it_value: input_value,
        };
        timerfd_settime(&self.descriptor, TimerfdTimerFlags::empty(), &new_item).map(|_| ())
    }

    /// consumes the pending expiration. returns `false` if the clock had not expired.
    ///
    /// # Errors
    /// system errors other than `EAGAIN` and `EINTR`.
    pub fn consume(&self) -> rustix::io::Result<bool> {
        let mut counter = [0_u8; 8];
        loop {
            match rustix::io::read(&self.descriptor, &mut counter) {
                Ok(_) => return Ok(true),
                Err(Errno::AGAIN) => return Ok(false),
                Err(Errno::INTR) => {}
                Err(error) => return Err(error),
            }
        }
    }
}

impl AsFd for ClockTimeout {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.descriptor.as_fd()
    }
}

fn a_timespec(duration: Duration) -> Timespec {
    Timespec {
        tv_sec: i64::try_from(duration.as_secs()).unwrap_or(i64::MAX),
        tv_nsec: i64::from(duration.subsec_nanos()),
    }
}

#[cfg(test)]
mod test_suite {
    use std::time::{Duration, Instant};

    use rustix::io::Errno;

    use super::ClockTimeout;
    use crate::{InterestSocket, wait_socket};

    fn wait_until_ready(clock: &ClockTimeout, deadline: Duration) -> bool {
        wait_socket(clock, InterestSocket::Reading, Instant::now() + deadline).is_ok()
    }

    /// Checks that the whole time passed without a shot. Another error is not silence.
    fn stays_silent(clock: &ClockTimeout, time: Duration) -> bool {
        let limit = Instant::now() + time;
        wait_socket(clock, InterestSocket::Reading, limit) == Err(Errno::TIMEDOUT)
    }

    #[test]
    fn fires_once_when_deadline_expires() -> rustix::io::Result<()> {
        let clock = ClockTimeout::new_item()?;
        assert!(!clock.consume()?, "desarmado no hay disparo");
        clock.assemble(Some(Duration::from_millis(10)))?;
        assert!(wait_until_ready(&clock, Duration::from_secs(2)));
        assert!(clock.consume()?);
        assert!(!clock.consume()?, "el disparo se consume una sola vez");
        assert!(
            stays_silent(&clock, Duration::from_millis(30)),
            "no se repite"
        );
        Ok(())
    }

    #[test]
    fn rearm_replaces_timeout_and_disarm_cancels_it() -> rustix::io::Result<()> {
        let clock = ClockTimeout::new_item()?;
        clock.assemble(Some(Duration::from_secs(60)))?;
        clock.assemble(Some(Duration::from_millis(5)))?;
        assert!(wait_until_ready(&clock, Duration::from_secs(2)));
        assert!(clock.consume()?);

        clock.assemble(Some(Duration::from_millis(20)))?;
        clock.assemble(None)?;
        assert!(stays_silent(&clock, Duration::from_millis(80)));
        Ok(())
    }

    #[test]
    fn zero_timeout_fires_immediately() -> rustix::io::Result<()> {
        let clock = ClockTimeout::new_item()?;
        clock.assemble(Some(Duration::ZERO))?;
        assert!(wait_until_ready(&clock, Duration::from_secs(2)));
        assert!(clock.consume()?);
        Ok(())
    }
}
