//! Splits the reader keys into the two lists that the compositor accepts (decision 0111).

pub(crate) const KEYPAD_INSERT: u32 = 0xFF9E;
const SHIFT: u32 = 0x1;
// Caps lock, number lock and both.
const LOCKS: [u32; 4] = [0, 0x2, 0x10, 0x12];

/// Keys to grab while the reader runs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReaderGrabs {
    pub modifiers: Vec<u32>,
    pub keystrokes: Vec<(u32, u32)>,
}

impl ReaderGrabs {
    /// Keypad Insert is a plain keystroke: as a modifier, a lost release blocks the keyboard.
    #[must_use]
    pub fn from_symbols(symbols: &[u32]) -> Self {
        let mut grabs = Self::default();
        for &symbol in symbols {
            if symbol == KEYPAD_INSERT {
                let states = LOCKS.iter().flat_map(|lock| [*lock, lock | SHIFT]);
                grabs.keystrokes.extend(states.map(|state| (symbol, state)));
            } else {
                grabs.modifiers.push(symbol);
            }
        }
        grabs
    }
}

/// Every reader key again, from both lists.
#[cfg(any(test, target_os = "linux"))]
pub(crate) fn every_reader_key(modifiers: &[u32], keystrokes: &[(u32, u32)]) -> Vec<u32> {
    let has_keypad = keystrokes
        .iter()
        .any(|(symbol, _)| *symbol == KEYPAD_INSERT);
    let keypad = has_keypad.then_some(KEYPAD_INSERT);
    modifiers.iter().copied().chain(keypad).collect()
}

#[cfg(test)]
mod test_suite {
    use super::*;

    #[test]
    fn keypad_insert_is_a_keystroke_and_never_a_modifier() {
        let grabs = ReaderGrabs::from_symbols(&[0xFFE5, 0xFF63, KEYPAD_INSERT]);
        assert_eq!(grabs.modifiers, [0xFFE5, 0xFF63]);
        assert_eq!(grabs.keystrokes.len(), 8);
        assert!(grabs.keystrokes.contains(&(KEYPAD_INSERT, 0)));
        assert!(grabs.keystrokes.contains(&(KEYPAD_INSERT, 0x13)));
        // a held movement goes on with any of them
        let every = every_reader_key(&grabs.modifiers, &grabs.keystrokes);
        assert_eq!(every, [0xFFE5, 0xFF63, KEYPAD_INSERT]);
    }

    #[test]
    fn without_keypad_insert_there_are_no_keystrokes() {
        let grabs = ReaderGrabs::from_symbols(&[0xFFE5]);
        assert_eq!(grabs.modifiers, [0xFFE5]);
        assert_eq!(grabs.keystrokes, []);
        assert_eq!(every_reader_key(&grabs.modifiers, &[]), [0xFFE5]);
    }
}
