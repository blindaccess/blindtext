//! What the session bus says of the other reader.
//!
//! Only the last state counts, so it is kept apart from any queue that could fill up: a burst of
//! copies must never hide that Orca has left.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use infrastructure_dbus::ChangeOwner;

use super::{NAME_MONITOR, NAME_ORCA, NAME_ORCA_1};

/// The names that a running Orca may have. Each one has its bit in the state.
pub(super) const NAMES: [&str; 2] = [NAME_ORCA_1, NAME_ORCA];

/// What is known now of Orca.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OrcaNow {
    /// At least one of its names has an owner.
    pub is_present: bool,
    /// The keyboard monitor was released since the last look.
    pub released_keyboard: bool,
}

/// The bits of the names that have an owner.
const OWNED: u8 = (1 << NAMES.len()) - 1;

#[derive(Default)]
pub(super) struct OtherReader {
    /// A bit for each name that has an owner and, above them, one for each name that a signal told.
    names: AtomicU8,
    released: AtomicBool,
}

impl OtherReader {
    // Note a change of owner, and tell whether it matters to this reader.
    pub(super) fn note(&self, change: &ChangeOwner<'_>) -> bool {
        let has_owner = !change.owner_new.is_empty();
        if change.object_name == NAME_MONITOR {
            // Whoever takes it is this reader, or another one that also says its own name.
            self.released.fetch_or(!has_owner, Ordering::AcqRel);
            return !has_owner;
        }
        let Some(index) = NAMES.iter().position(|name| *name == change.object_name) else {
            return false;
        };
        self.set(index, |names, bit, told| {
            let owned = if has_owner { names | bit } else { names & !bit };
            Some(owned | told)
        });
        true
    }

    // Take the answer about a name, unless a signal already told it: the bus gives both in order,
    // so the signal is never older.
    pub(super) fn answer(&self, index: usize, has_owner: bool) {
        self.set(index, |names, bit, told| {
            (has_owner && names & told == 0).then_some(names | bit)
        });
    }

    // Change the bits of a name in a single step, because two threads write them.
    fn set(&self, index: usize, change: impl Fn(u8, u8, u8) -> Option<u8>) {
        let bit = 1 << index;
        let told = bit << NAMES.len();
        let _ = self
            .names
            .try_update(Ordering::AcqRel, Ordering::Acquire, |names| {
                change(names, bit, told)
            });
    }

    pub(super) fn is_present(&self) -> bool {
        self.names.load(Ordering::Acquire) & OWNED != 0
    }

    pub(super) fn look(&self) -> OrcaNow {
        OrcaNow {
            is_present: self.is_present(),
            released_keyboard: self.released.swap(false, Ordering::AcqRel),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change<'a>(object_name: &'a str, owner_new: &'a str) -> ChangeOwner<'a> {
        ChangeOwner {
            object_name,
            owner_previous: "",
            owner_new,
        }
    }

    // Orca is there until its last name is free, whatever the order.
    #[test]
    fn orca_leaves_with_its_last_name() {
        for (first, last) in [(NAME_ORCA, NAME_ORCA_1), (NAME_ORCA_1, NAME_ORCA)] {
            let other = OtherReader::default();
            assert!(!other.is_present());
            assert!(other.note(&change(first, ":1.9")) && other.note(&change(last, ":1.9")));
            assert!(other.note(&change(first, "")));
            assert!(other.is_present());
            assert!(other.note(&change(last, "")));
            assert!(!other.is_present());
        }
    }

    // The bus answered that Orca was there, and Orca left before anybody noted that answer.
    #[test]
    fn an_answer_never_undoes_a_signal() {
        let other = OtherReader::default();
        for index in 0..NAMES.len() {
            other.answer(index, true);
        }
        assert!(other.is_present());
        let other = OtherReader::default();
        assert!(other.note(&change(NAME_ORCA, "")));
        other.answer(1, true);
        assert!(!other.is_present());
        // the other name has no news, so its answer counts
        other.answer(0, true);
        assert!(other.is_present());
        assert!(other.note(&change(NAME_ORCA_1, "")));
        assert!(!other.is_present());
    }

    // The keyboard is told as released once, and nobody else's names matter.
    #[test]
    fn only_a_released_keyboard_is_told() {
        let other = OtherReader::default();
        let released = |other: &OtherReader| other.look().released_keyboard;
        assert!(!other.note(&change(NAME_MONITOR, ":1.7")) && !released(&other));
        assert!(!other.note(&change(":1.8", ":1.8")) && !released(&other));
        assert!(other.note(&change(NAME_MONITOR, "")));
        assert!(released(&other) && !released(&other));
    }
}
