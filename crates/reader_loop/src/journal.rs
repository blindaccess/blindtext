//! Remember speech activity without retaining text outside explicit captures.

use std::time::Instant;

use super::surroundings::ReaderLaunch;
use messages::speak_focus::CAPACITY_PHRASE_FOCUS_WITH_ANCESTORS;

/// Slots reserved at the start; phrases that do not fit are counted as lost.
pub const SLOTS_LOG: usize = 1024;

/// A phrase said and the cause that originated it.
#[derive(Debug)]
pub struct Said {
    pub cause: u32,
    /// When the voice took it.
    pub at: Instant,
    pub phrase: String,
}

/// The phrases said, in order.
pub struct Log {
    slots: Vec<Said>,
    consumed: usize,
    losses: u64,
    has_spoken: bool,
}

impl Default for Log {
    fn default() -> Self {
        Self::new()
    }
}

impl Log {
    /// Enable phrase storage only for diagnostics or an explicit test capture.
    #[must_use]
    pub fn for_launch(launch: ReaderLaunch, capture: bool) -> Self {
        if launch == ReaderLaunch::Diagnostic || capture {
            return Self::new();
        }
        Self::without_text()
    }

    // Keep the default journal empty until a capture is requested.
    pub(super) const fn without_text() -> Self {
        Self {
            slots: Vec::new(),
            consumed: 0,
            losses: 0,
            has_spoken: false,
        }
    }

    // Use the same decision for retention and the spoken warning.
    pub(super) fn recording(&self) -> bool {
        !self.slots.is_empty()
    }

    // Focus recovery needs only the fact that an announcement was made.
    pub(super) const fn has_spoken(&self) -> bool {
        self.has_spoken
    }

    // Reserve diagnostic slots before the event loop starts.
    #[must_use]
    pub fn new() -> Self {
        let slots = (0..SLOTS_LOG)
            .map(|_| Said {
                cause: 0,
                at: Instant::now(),
                phrase: String::with_capacity(CAPACITY_PHRASE_FOCUS_WITH_ANCESTORS),
            })
            .collect();
        Self {
            slots,
            consumed: 0,
            losses: 0,
            has_spoken: false,
        }
    }

    /// Records the phrase of a cause; if no slot is left, counts it as lost.
    pub fn note(&mut self, cause: u32, phrase: &str) {
        self.has_spoken = true;
        if !self.recording() {
            return;
        }
        let Some(slot_index) = self.slots.get_mut(self.consumed) else {
            self.losses += 1;
            return;
        };
        slot_index.cause = cause;
        slot_index.at = Instant::now();
        slot_index.phrase.clear();
        slot_index.phrase.push_str(phrase);
        self.consumed += 1;
    }

    /// What has been said so far, in order.
    pub fn spoken(&self) -> impl Iterator<Item = &Said> {
        self.slots.iter().take(self.consumed)
    }

    /// Phrases that did not fit for lack of slots.
    #[must_use]
    pub const fn losses(&self) -> u64 {
        self.losses
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    // Normal launches must not retain speech even after focus recovery.
    #[test]
    fn private_speech_activity() {
        for launch in [ReaderLaunch::Standard, ReaderLaunch::Replace] {
            let mut journal = Log::for_launch(launch, false);
            assert!(!journal.recording());
            assert!(!journal.has_spoken());
            journal.note(1, "synthetic entry");
            assert!(journal.has_spoken());
            assert!(journal.slots.is_empty());
            assert_eq!(journal.spoken().count(), 0);
            assert_eq!(journal.losses(), 0);
        }
    }

    // Keep diagnostic output and explicit behavior captures available.
    #[test]
    fn explicit_speech_capture() {
        for mut journal in [
            Log::for_launch(ReaderLaunch::Diagnostic, false),
            Log::for_launch(ReaderLaunch::Standard, true),
        ] {
            journal.note(1, "synthetic entry");
            assert!(journal.recording());
            assert_eq!(journal.spoken().next().unwrap().phrase, "synthetic entry");
        }
    }

    #[test]
    fn marks_in_order_and_reuses_slots() {
        let mut journal = Log::new();
        journal.note(1, "Aceptar, botón");
        journal.note(2, "Cancelar, botón");
        let spoken: Vec<(u32, &str)> = journal
            .spoken()
            .map(|declared_value| (declared_value.cause, declared_value.phrase.as_str()))
            .collect();
        assert_eq!(spoken, [(1, "Aceptar, botón"), (2, "Cancelar, botón")]);
        assert_eq!(journal.losses(), 0);
    }

    #[test]
    fn counts_drops_when_no_slots_are_free() {
        let mut journal = Log::new();
        for cause in 0..u32::try_from(SLOTS_LOG + 3).unwrap() {
            journal.note(cause, "x");
        }
        assert_eq!(journal.spoken().count(), SLOTS_LOG);
        assert_eq!(journal.losses(), 3);
    }
}
