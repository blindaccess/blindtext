//! Opens the session bus again after its connection ended.
//!
//! Without it the reader would not see Orca, the clipboard or a second reader that takes its
//! name, and nobody would tell the user.

use std::error::Error;
use std::time::Instant;

use infrastructure_wayland::coexistence::{ReaderOwnershipError, Watcher};

use super::ReaderLoop;
use super::retry::KeyboardRetry;
use crate::screen_reader::reader_start::connect;

/// The wait for the next attempt, and what another reader did in the meantime.
#[derive(Default)]
pub(in super::super) struct BusRenewal {
    retry: Option<KeyboardRetry>,
    replaced: bool,
}

impl BusRenewal {
    /// Start the attempts once for each loss.
    pub(super) fn note_loss(&mut self, now: Instant) {
        self.retry
            .get_or_insert_with(|| KeyboardRetry::after_loss(now));
    }

    // Tell whether it is time for an attempt, and count it.
    fn starts_attempt(&mut self, now: Instant) -> bool {
        let Some(retry) = self.retry.as_mut().filter(|retry| retry.due(now)) else {
            return false;
        };
        retry.attempt(now);
        !self.replaced
    }
}

impl super::Coexistence {
    /// Whether another reader has taken the place of this one.
    pub(in super::super) fn reader_replaced(&self) -> bool {
        let watcher = self.link.as_ref().map(|link| &link.watcher);
        self.renewal.replaced || watcher.is_some_and(Watcher::reader_replaced)
    }
}

impl ReaderLoop {
    // Take the names and the notices of the session bus again.
    pub(super) fn renew_session_bus(&mut self) -> Result<(), Box<dyn Error>> {
        let Some(coexistence) = self.coexistence.as_mut() else {
            return Ok(());
        };
        if !coexistence.renewal.starts_attempt(Instant::now()) {
            return Ok(());
        }
        let Some(mut link) = connect() else {
            return Ok(());
        };
        if coexistence.has_name
            && let Err(error) = link.watcher.claim_reader(false)
        {
            // Two readers must not speak at once, and the other one started later.
            coexistence.renewal.replaced = matches!(error, ReaderOwnershipError::AlreadyOwned);
            return Ok(());
        }
        coexistence.renewal.retry = None;
        coexistence.link = Some(link);
        // The answers to the previous connection will not come.
        coexistence.reading = None;
        coexistence.editing = None;
        self.value_copy.clipboard = None;
        self.follow_orca()
    }
}

#[cfg(test)]
mod test_suite {
    use std::time::Duration;

    use super::*;

    // One loss starts one series of attempts, and a newer reader ends them.
    #[test]
    fn a_loss_is_retried_until_another_reader_appears() {
        let now = Instant::now();
        let mut renewal = BusRenewal::default();
        assert!(!renewal.starts_attempt(now + Duration::from_secs(60)));
        renewal.note_loss(now);
        renewal.note_loss(now + Duration::from_millis(900));
        assert!(!renewal.starts_attempt(now));
        assert!(renewal.starts_attempt(now + Duration::from_secs(1)));
        assert!(!renewal.starts_attempt(now + Duration::from_secs(2)));
        renewal.replaced = true;
        assert!(!renewal.starts_attempt(now + Duration::from_secs(60)));
    }
}
