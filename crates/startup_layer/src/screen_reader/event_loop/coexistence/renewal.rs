//! Opens the session bus again after its connection ended.
//!
//! Without it the reader would not see Orca, the clipboard or a second reader that takes its
//! name, and nobody would tell the user.

use std::error::Error;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Instant;

use infrastructure_wayland::coexistence::{ReaderOwnershipError, Watcher};

use super::ReaderLoop;
use crate::screen_reader::reader_start::{SessionLink, connect};
use application_layer::keyboard_retry::KeyboardRetry;

/// How an attempt ended.
enum Attempt {
    Connected(Box<SessionLink>),
    /// Two readers must not speak at once, and the other one started later.
    Replaced,
    Failed,
}

/// The wait for the next attempt, and what another reader did in the meantime.
#[derive(Default)]
pub(in super::super) struct BusRenewal {
    retry: Option<KeyboardRetry>,
    replaced: bool,
    /// The attempt that another thread makes. A bus may take seconds, and the keys do not wait.
    under_way: Option<Receiver<Attempt>>,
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

    // Connect in another thread, which wakes this one at the end.
    fn start(&mut self, has_name: bool) {
        let (ended, under_way) = channel();
        let reader = std::thread::current();
        let connecting = std::thread::Builder::new().name("session_bus".to_owned());
        let started = connecting.spawn(move || {
            let attempt = match connect(&reader) {
                None => Attempt::Failed,
                Some(mut link) if has_name => match link.watcher.claim_reader(false) {
                    Ok(()) => Attempt::Connected(Box::new(link)),
                    Err(ReaderOwnershipError::AlreadyOwned) => Attempt::Replaced,
                    Err(_) => Attempt::Failed,
                },
                Some(link) => Attempt::Connected(Box::new(link)),
            };
            let _ = ended.send(attempt);
            reader.unpark();
        });
        self.under_way = started.is_ok().then_some(under_way);
    }

    // Take the connection of an attempt that has ended well.
    fn take_link(&mut self) -> Option<SessionLink> {
        let attempt = match self.under_way.as_ref()?.try_recv() {
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Attempt::Failed,
            Ok(attempt) => attempt,
        };
        self.under_way = None;
        match attempt {
            Attempt::Connected(link) => {
                self.retry = None;
                return Some(*link);
            }
            Attempt::Replaced => self.replaced = true,
            Attempt::Failed => {}
        }
        None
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
        let renewal = &mut coexistence.renewal;
        if renewal.under_way.is_none() && renewal.starts_attempt(Instant::now()) {
            renewal.start(coexistence.has_name);
        }
        let Some(link) = renewal.take_link() else {
            return Ok(());
        };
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

    // The reader goes on while a bus does not answer, and takes the end of the attempt later.
    #[test]
    fn an_attempt_is_taken_when_it_ends() {
        let mut renewal = BusRenewal::default();
        let (ended, under_way) = channel();
        renewal.under_way = Some(under_way);
        assert!(renewal.take_link().is_none() && renewal.under_way.is_some());
        ended.send(Attempt::Replaced).unwrap();
        assert!(renewal.take_link().is_none());
        assert!(renewal.replaced && renewal.under_way.is_none());
    }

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
