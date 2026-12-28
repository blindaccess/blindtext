//! Observable state of keyboard locks.

/// Result of querying the same lock key on the available keyboards.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum KeyboardLockState {
    #[default]
    Unknown,
    Off,
    On,
    Conflicting,
}

impl KeyboardLockState {
    /// Incorporates an observation and keeps the disagreements.
    #[must_use]
    pub const fn with_observation(self, active: Option<bool>) -> Self {
        match (self, active) {
            (Self::Unknown, Some(false)) => Self::Off,
            (Self::Unknown, Some(true)) => Self::On,
            (Self::Off, Some(true)) | (Self::On, Some(false)) => Self::Conflicting,
            _ => self,
        }
    }
}

/// The keys whose lock the reader tells when it changes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LockKey {
    Caps,
    Num,
}

/// States of the usual keyboard locks.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct KeyboardLocks {
    pub caps_lock: KeyboardLockState,
    pub num_lock: KeyboardLockState,
    pub scroll_lock: KeyboardLockState,
}

#[cfg(test)]
mod tests {
    use super::KeyboardLockState::*;

    #[test]
    fn keeps_unknown_and_conflicting_separate_from_off() {
        assert_eq!(Unknown.with_observation(None), Unknown);
        assert_eq!(Unknown.with_observation(Some(false)), Off);
        assert_eq!(Unknown.with_observation(Some(true)), On);
        assert_eq!(
            Off.with_observation(Some(true)).with_observation(None),
            Conflicting
        );
        assert_eq!(On.with_observation(None), On);
    }
}
