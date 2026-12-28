//! Reader chords for a compositor that grabs only the combinations it is told (decision 0124).

use std::sync::atomic::{AtomicBool, Ordering};

/// Room that the chords add to the message of the grabs.
pub(crate) const BYTES_CHORDS: usize = LIMIT_MODIFIERS * 224 * STATES.len() * 8;

/// Whether the compositor grabs only the combinations it is told.
#[derive(Debug, Default)]
pub(crate) struct ExplicitChords(AtomicBool);

impl ExplicitChords {
    pub(crate) fn learn(&self, needed: bool) {
        self.0.store(needed, Ordering::Relaxed);
    }

    pub(crate) fn needed(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

// The protocol numbers the reader keys from this bit.
const FIRST_READER_BIT: u32 = 15;
const LIMIT_MODIFIERS: usize = 2;
const CAPS_LOCK: u32 = 0xFFE5;
const LOCK: u32 = 0x2;
const NUM_LOCK: u32 = 0x10;
// Nothing, Shift, Control and both, with each lock on or off.
const STATES: [u32; 16] = with_locks([0x0, 0x1, 0x4, 0x5]);
// ASCII, the letters and signs of Western Europe, and the editing, function and keypad keys.
const SYMBOLS: [(u32, u32); 20] = [
    (0x20, 0x7E),
    (0xA1, 0xA1),
    (0xAA, 0xAA),
    (0xAC, 0xAC),
    (0xB0, 0xB0),
    (0xBA, 0xBA),
    (0xBF, 0xD6),
    (0xD8, 0xF6),
    (0xF8, 0xFF),
    (0xFE20, 0xFE20),
    (0xFF08, 0xFF09),
    (0xFF0D, 0xFF0D),
    (0xFF1B, 0xFF1B),
    (0xFF50, 0xFF57),
    (0xFF67, 0xFF67),
    (0xFF8D, 0xFF8D),
    (0xFF95, 0xFF9F),
    (0xFFAA, 0xFFB9),
    (0xFFBE, 0xFFC9),
    (0xFFFF, 0xFFFF),
];

// Repeat each state with Caps Lock, with Num Lock and with both.
const fn with_locks(states: [u32; 4]) -> [u32; 16] {
    let mut all = [0; 16];
    let mut index = 0;
    while index < all.len() {
        let locks = [0, LOCK, NUM_LOCK, LOCK | NUM_LOCK][index / states.len()];
        all[index] = states[index % states.len()] | locks;
        index += 1;
    }
    all
}

/// Pairs every reader key with the keys and states that a command can use.
pub(crate) fn chords(modifiers: &[u32]) -> impl Iterator<Item = (u32, u32)> + '_ {
    let bits = FIRST_READER_BIT..;
    modifiers
        .iter()
        .take(LIMIT_MODIFIERS)
        .zip(bits)
        .flat_map(|(&modifier, bit)| {
            // Caps Lock counts as pressed while it is held.
            let is_whole = move |state: &u32| modifier != CAPS_LOCK || state & LOCK != 0;
            let symbols = SYMBOLS.iter().flat_map(|&(first, last)| first..=last);
            symbols.flat_map(move |symbol| {
                let states = STATES.into_iter().filter(is_whole);
                states.map(move |state| (symbol, state | (1 << bit)))
            })
        })
}

#[cfg(test)]
mod test_suite {
    use super::*;

    const INSERT: u32 = 0xFF63;

    #[test]
    fn each_reader_key_has_its_own_bit_and_caps_lock_adds_its_state() {
        let pairs: Vec<_> = chords(&[CAPS_LOCK, INSERT]).collect();
        assert!(pairs.contains(&(0x74, 0x8002)));
        assert!(pairs.contains(&(0x54, 0x8003)));
        assert!(pairs.contains(&(0x74, 0x1_0000)));
        assert!(pairs.contains(&(0xFF54, 0x1_0005)));
        // the compositor also compares the locks
        for locks in [LOCK, NUM_LOCK, LOCK | NUM_LOCK] {
            assert!(pairs.contains(&(0x74, 0x1_0000 | locks)));
            assert!(pairs.contains(&(0x54, 0x1_0001 | locks)));
        }
        assert!(pairs.contains(&(0x74, 0x8012)) && !pairs.contains(&(0x74, 0x8010)));
        assert!(
            !pairs
                .iter()
                .any(|(_, state)| state >> FIRST_READER_BIT == 0)
        );
    }

    #[test]
    fn the_chords_fit_in_their_room() {
        assert!(chords(&[CAPS_LOCK, INSERT, 0xFFEB]).count() * 8 <= BYTES_CHORDS);
        assert_eq!(chords(&[]).count(), 0);
    }

    #[test]
    fn every_command_of_the_reader_is_covered() {
        let pairs: Vec<_> = chords(&[INSERT]).collect();
        for shortcut in domain::SHORTCUTS_READER {
            if shortcut.mask == domain::MASK_READER {
                assert!(
                    pairs.contains(&(shortcut.symbol, shortcut.state_xkb | 0x8000)),
                    "{:#x} {:#x}",
                    shortcut.symbol,
                    shortcut.state_xkb
                );
            }
        }
    }
}
