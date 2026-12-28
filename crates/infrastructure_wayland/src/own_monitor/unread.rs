//! The keys that pass to the applications while nobody knows what they mean.

/// More keys than anybody holds at once.
const HELD_AT_ONCE: usize = 32;

/// The keys that passed unread and are still down. Their release passes too, whatever they mean by
/// then: the application would keep them pressed, and the layout too.
#[derive(Debug)]
pub(super) struct UnreadKeys(Vec<u16>);

impl UnreadKeys {
    /// Reserves everything that a key may need.
    pub(super) fn new() -> Self {
        Self(Vec::with_capacity(HELD_AT_ONCE))
    }

    /// Tells whether a press or a release passes unread. A press does while the layout of the
    /// keyboard is not known.
    pub(super) fn passes(&mut self, code: u16, pressed: bool, is_known: bool) -> bool {
        let held = self.0.iter().position(|held| *held == code);
        if let Some(index) = held {
            self.0.swap_remove(index);
        }
        if !pressed {
            return held.is_some();
        }
        if !is_known {
            self.0.push(code);
        }
        !is_known
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    const CAPS_LOCK: u16 = 58;
    const LETTER: u16 = 30;

    // A key that passed goes up unread also with the layout already there, and only once.
    #[test]
    fn a_release_follows_its_press() {
        let mut keys = UnreadKeys::new();
        assert!(keys.passes(CAPS_LOCK, true, false));
        assert!(!keys.passes(LETTER, false, false));
        assert!(!keys.passes(LETTER, true, true));
        assert!(keys.passes(CAPS_LOCK, false, true));
        assert!(!keys.passes(CAPS_LOCK, false, true));
        assert!(!keys.passes(LETTER, false, true));
        // without the release, the next press with a layout is read as any other
        assert!(keys.passes(CAPS_LOCK, true, false));
        assert!(!keys.passes(CAPS_LOCK, true, true));
        assert!(!keys.passes(CAPS_LOCK, false, true));
    }
}
