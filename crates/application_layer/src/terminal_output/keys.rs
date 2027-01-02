//! Correlates a terminal key with a nearby individual insertion.

use domain::ObjectId;

use crate::marks::Key;

pub(super) const CAPACITY: usize = 8;
const MAXIMUM_LEAD_NS: u64 = 20_000_000;
/// A terminal in an old computer takes longer to write what is typed.
const LONGEST_DELAY_NS: u64 = 1_000_000_000;

#[derive(Clone, Copy, Debug)]
struct TerminalKey {
    character: char,
    arrival: u64,
    cause: u32,
}

/// Pending terminal keys of the focus.
#[derive(Debug, Default)]
pub(super) struct TerminalKeys {
    focus: Option<ObjectId>,
    recent: [Option<TerminalKey>; CAPACITY],
    next: usize,
}

impl TerminalKeys {
    /// Forgets the keys when the terminal changes.
    pub(super) fn keep_focus(&mut self, focus: Option<ObjectId>) {
        if self.focus != focus {
            self.recent.fill(None);
            self.focus = focus;
        }
    }

    /// Stores a printable key, or invalidates the earlier ones when a command is pressed.
    pub(super) fn record(&mut self, focus: ObjectId, character: Option<char>, key: Key) {
        self.keep_focus(Some(focus));
        let Some(character) = character else {
            self.recent.fill(None);
            return;
        };
        self.recent[self.next] = Some(TerminalKey {
            character,
            arrival: key.arrival_ns,
            cause: key.cause,
        });
        self.next = (self.next + 1) % CAPACITY;
    }

    /// The cause of the first key that waits for this space, which is forgotten.
    pub(super) fn consume_space(&mut self, text: &str, timestamp: u64) -> Option<u32> {
        if text != " " {
            return None;
        }
        self.take_first(' ', timestamp).map(|key| key.cause)
    }

    /// Consumes a single temporal match.
    pub(super) fn consume_echo(&mut self, text: &str, timestamp: u64) -> bool {
        let mut characters = text.chars();
        let (Some(character), None) = (characters.next(), characters.next()) else {
            return false;
        };
        self.take_first(character, timestamp).is_some()
    }

    // Takes the key that came first among the ones that may have written this character.
    fn take_first(&mut self, character: char, timestamp: u64) -> Option<TerminalKey> {
        self.recent
            .iter_mut()
            .filter(|key| key.is_some_and(|key| key.fits(character, timestamp)))
            .min_by_key(|key| key.map(|key| key.arrival))?
            .take()
    }
}

impl TerminalKey {
    // Tolerates the accessibility bus arriving before the keyboard monitor.
    fn fits(self, character: char, timestamp: u64) -> bool {
        self.character == character
            && timestamp.saturating_sub(self.arrival) <= LONGEST_DELAY_NS
            && self.arrival.saturating_sub(timestamp) <= MAXIMUM_LEAD_NS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(cause: u32, arrival_ns: u64) -> Key {
        Key {
            cause,
            arrival_ns,
            answered: false,
        }
    }

    // Two equal letters are taken in the order in which they came, also after the ring turns around.
    #[test]
    fn the_first_of_two_equal_letters_goes_first() {
        const MS: u64 = 1_000_000;
        let mut keys = TerminalKeys::default();
        let focus = ObjectId::new(1).unwrap();
        for (place, letter) in ('a'..='g').enumerate() {
            let place = u32::try_from(place).unwrap();
            keys.record(focus, Some(letter), key(place, u64::from(place) * MS));
        }
        keys.record(focus, Some('m'), key(8, 200 * MS));
        keys.record(focus, Some('m'), key(9, 260 * MS));
        assert!(keys.consume_echo("m", 270 * MS));
        assert!(keys.consume_echo("m", 330 * MS));
        assert!(!keys.consume_echo("m", 335 * MS));
    }

    // The space of a key is told once, and the ones of the output are not.
    #[test]
    fn only_the_space_of_a_key_counts() {
        let mut keys = TerminalKeys::default();
        let focus = ObjectId::new(1).unwrap();
        assert_eq!(keys.consume_space(" ", 10), None);
        keys.record(focus, Some(' '), key(1, 100_000_000));
        keys.record(focus, Some(' '), key(2, 110_000_000));
        // one that was written long before is not theirs
        assert_eq!(keys.consume_space(" ", 50_000_000), None);
        assert_eq!(keys.consume_space("  ", 120_000_000), None);
        let mut next = || keys.consume_space(" ", 120_000_000);
        assert_eq!([next(), next(), next()], [Some(1), Some(2), None]);
    }

    #[test]
    fn only_suppresses_one_nearby_single_character() {
        let mut keys = TerminalKeys::default();
        let focus = ObjectId::new(1).unwrap();
        keys.record(focus, Some('m'), key(1, 200_000_000));
        assert!(!keys.consume_echo("m\n", 201_000_000));
        assert!(!keys.consume_echo("m", 1_300_000_000));
        assert!(keys.consume_echo("m", 195_000_000));
        assert!(!keys.consume_echo("m", 201_000_000));
    }

    // A slow terminal takes more than a moment to write a letter, and a command leaves the ones before.
    #[test]
    fn a_late_letter_is_still_of_its_key() {
        let focus = ObjectId::new(1).unwrap();
        for (is_command, expected) in [(false, true), (true, false)] {
            let mut keys = TerminalKeys::default();
            keys.record(focus, Some('m'), key(1, 200_000_000));
            if is_command {
                keys.record(focus, None, key(2, 210_000_000));
            }
            assert_eq!(keys.consume_echo("m", 350_000_000), expected);
            assert!(!keys.consume_echo("m", 360_000_000));
        }
    }

    #[test]
    fn a_key_does_not_follow_focus_to_another_terminal() {
        let mut keys = TerminalKeys::default();
        keys.record(ObjectId::new(1).unwrap(), Some('x'), key(1, 200_000_000));
        keys.keep_focus(ObjectId::new(2));
        assert!(!keys.consume_echo("x", 201_000_000));
    }
}
