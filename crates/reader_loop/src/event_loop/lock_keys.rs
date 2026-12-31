//! Says that Caps Lock or Num Lock has just changed, because nothing else tells it without seeing.

use crate::LoopError;
use std::fmt::Write as _;
use std::time::Instant;

use domain::{KeyEvent, KeyboardLocks, LockKey};
use messages::keyboard_locks::lock_changed;

use super::ReaderLoop;

impl ReaderLoop {
    /// Says the new state of the lock that this key changes.
    pub(super) fn follow_lock_key(&mut self, key: KeyEvent) -> Result<(), LoopError> {
        match self.commands.lock_keys.follow(key, Instant::now()) {
            Some((lock, on)) => self.say_lock(lock, on),
            None => Ok(()),
        }
    }

    /// Looks at the lights once the desktop has had time to change them.
    pub(super) fn check_lock_lights(&mut self) -> Result<(), LoopError> {
        if !self.commands.lock_keys.take_due(Instant::now()) {
            return Ok(());
        }
        let locks = self.current_locks();
        match self
            .commands
            .lock_keys
            .compare(locks.caps_lock, Instant::now())
        {
            Some(on) => self.say_lock(LockKey::Caps, on),
            None => Ok(()),
        }
    }

    /// The locks as the applications see them.
    pub(super) fn current_locks(&self) -> KeyboardLocks {
        let mut locks = self.desk.host.keyboard_locks();
        if let Some(own) = self.own_keyboard_locks() {
            locks.caps_lock = own.caps_lock;
            locks.num_lock = own.num_lock;
        }
        locks
    }

    // Say the state of a lock.
    fn say_lock(&mut self, lock: LockKey, on: bool) -> Result<(), LoopError> {
        let cause = self.desk.causes.of_source(self.desk.marker.now_ns());
        self.desk.phrase.clear();
        let _ = self
            .desk
            .phrase
            .write_str(lock_changed(lock, on, self.desk.language));
        self.say_response_command(cause)
    }
}
