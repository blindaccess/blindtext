//! The deadline of a total capture, which the loop itself fulfils.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use super::failures::{ErrorMonitorKeyboard, ErrorShutdownMonitor};

pub(super) const TIMEOUT_CAPTURE: Duration = Duration::from_secs(5);
pub(super) const CAPTURE_EXPIRED: u64 = u64::MAX;

// The deadline is nanoseconds from a shared monotonic origin. Zero is inactive; MAX is terminal.
// The CAS decides whether the renewal or the expiry won.
pub(super) struct GuardCapture {
    pub(super) origin_state: Instant,
    pub(super) deadline: AtomicU64,
    pub(super) close_out: OnceLock<Option<ErrorShutdownMonitor>>,
}

impl GuardCapture {
    pub(super) fn new() -> Self {
        Self {
            origin_state: Instant::now(),
            deadline: AtomicU64::new(0),
            close_out: OnceLock::new(),
        }
    }

    pub(super) fn renew(&self, activate: bool) -> Result<(), ErrorMonitorKeyboard> {
        loop {
            let previous = self.deadline.load(Ordering::Acquire);
            if previous == CAPTURE_EXPIRED {
                return Err(self.error_expiry());
            }
            if !activate && previous == 0 {
                return Err(ErrorMonitorKeyboard::Configuration);
            }
            let currently = self.origin_state.elapsed().as_nanos();
            if previous != 0 && currently >= u128::from(previous) {
                return Err(self.error_expiry());
            }
            let new_item = currently
                .checked_add(TIMEOUT_CAPTURE.as_nanos())
                .and_then(|input_value| u64::try_from(input_value).ok())
                .filter(|input_value| *input_value < CAPTURE_EXPIRED)
                .ok_or(ErrorMonitorKeyboard::Deadline)?;
            if self
                .deadline
                .compare_exchange(previous, new_item, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                return Ok(());
            }
        }
    }

    pub(super) fn disarm(&self) -> bool {
        loop {
            let deadline = self.deadline.load(Ordering::Acquire);
            if deadline == CAPTURE_EXPIRED
                || (deadline != 0 && self.origin_state.elapsed().as_nanos() >= u128::from(deadline))
            {
                return false;
            }
            if self
                .deadline
                .compare_exchange(deadline, 0, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                return true;
            }
        }
    }

    pub(super) fn expired_deadline(&self) -> bool {
        let deadline = self.deadline.load(Ordering::Acquire);
        deadline == CAPTURE_EXPIRED
            || (deadline != 0 && self.origin_state.elapsed().as_nanos() >= u128::from(deadline))
    }

    pub(super) fn error_expiry(&self) -> ErrorMonitorKeyboard {
        ErrorMonitorKeyboard::CaptureExpired {
            close_out: self.close_out.get().copied().flatten(),
        }
    }

    pub(super) fn watch(
        &self,
        shut: impl FnOnce() -> std::io::Result<()>,
    ) -> (Option<Instant>, bool) {
        loop {
            let deadline = self.deadline.load(Ordering::Acquire);
            if deadline == 0 {
                return (None, false);
            }
            if deadline == CAPTURE_EXPIRED {
                return (None, true);
            }
            let Some(upper_bound) = self
                .origin_state
                .checked_add(Duration::from_nanos(deadline))
            else {
                return (None, true);
            };
            if Instant::now() < upper_bound {
                return (Some(upper_bound), false);
            }
            if self
                .deadline
                .compare_exchange(
                    deadline,
                    CAPTURE_EXPIRED,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                )
                .is_ok()
            {
                let _ = self
                    .close_out
                    .set(shut().err().map(ErrorShutdownMonitor::from));
                return (None, true);
            }
        }
    }
}
