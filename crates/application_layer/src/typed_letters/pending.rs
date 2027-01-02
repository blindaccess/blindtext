//! The keys that wait for their letter, and the letters that wait for their key.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use domain::ObjectAddress;

use super::written_change::{ErasedText, WrittenChange, read_change};
use super::{ConfirmedLetter, LetterPlace, VALIDITY};

const CAPACITY: usize = 31;
const REPEATED: Duration = Duration::from_millis(50);

/// What was written, and where.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Insertion {
    pub hour: Instant,
    pub character: Option<char>,
    pub place: i32,
    /// When the object removed the text that this one takes the place of.
    pub replaced_ns: Option<u64>,
}

/// A key that may write a letter.
#[derive(Clone, Copy, Debug)]
pub struct TypedKey {
    pub character: char,
    /// The letter that it writes after a dead key.
    pub composed: Option<char>,
    pub cause: u32,
    pub hour: Instant,
    pub arrival_ns: Option<u64>,
    /// The key may be for the next focus: the reader knew that the field of now is public.
    pub travels: bool,
    /// The fields that lost the focus since then.
    pub fields_left: u8,
}

impl TypedKey {
    /// Tells whether the key writes this letter.
    pub(super) fn writes(&self, letter: char) -> bool {
        letter == self.character || Some(letter) == self.composed
    }

    // Tell whether the key wrote what was inserted.
    fn explains(&self, insertion: &Insertion) -> bool {
        let earlier = insertion.hour.min(self.hour);
        let later = insertion.hour.max(self.hour);
        let is_after_key = |removed_ns: u64| {
            self.arrival_ns
                .and_then(|arrival| removed_ns.checked_sub(arrival))
                .is_some_and(|wait| u128::from(wait) <= VALIDITY.as_nanos())
        };
        later.duration_since(earlier) <= VALIDITY
            && insertion.character.map_or(
                // what does not say its letter is of the field of its key, or of the next one
                self.fields_left < 2,
                |letter| self.writes(letter),
            )
            && insertion.replaced_ns.is_none_or(is_after_key)
    }
}

/// Who wrote a change of the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Author {
    Known,
    /// An object that nobody has asked yet, by its place among those that wrote.
    Unknown(usize),
}

impl Author {
    /// Once a writer is known, tells whether this change stays.
    pub fn settle(&mut self, writer: usize, allowed: bool) -> bool {
        if *self != Self::Unknown(writer) {
            return true;
        }
        *self = Self::Known;
        allowed
    }
}

/// What an object inserted.
struct Written {
    author: Author,
    source: ObjectAddress,
    insertion: Insertion,
    /// The same change, if it wrote a whole text again with one letter more.
    rewrite: Option<Insertion>,
}

impl Written {
    // Find the key that explains this change, and how. The letter that is new in a whole text
    // belongs to its key before any other key takes the first letter of that text.
    fn explained_by(&self, keys: &VecDeque<TypedKey>) -> Option<(usize, Insertion)> {
        [self.rewrite, Some(self.insertion)]
            .into_iter()
            .flatten()
            .find_map(|insertion| {
                let index = keys.iter().position(|key| key.explains(&insertion))?;
                Some((index, insertion))
            })
    }
}

/// The keys and the insertions that never met.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LostLetters {
    pub keys: u32,
    pub insertions: u32,
}

/// The keys and the insertions of the focus that have not met yet.
pub struct PendingLetters {
    /// Counted since the caller took them last.
    pub lost: LostLetters,
    keys: VecDeque<TypedKey>,
    insertions: VecDeque<Written>,
    erased: Option<ErasedText>,
}

impl Default for PendingLetters {
    // Reserve the memory before the first key.
    fn default() -> Self {
        Self {
            lost: LostLetters::default(),
            keys: VecDeque::with_capacity(CAPACITY),
            insertions: VecDeque::with_capacity(CAPACITY),
            erased: None,
        }
    }
}

impl PendingLetters {
    /// Keeps a key until its letter comes. One that waited too long does not stay in memory.
    pub fn save_key(&mut self, key: TypedKey) {
        self.keys
            .retain(|other| key.hour.saturating_duration_since(other.hour) <= VALIDITY);
        if self.keys.len() == CAPACITY {
            self.keys.pop_front();
            self.lost.keys += 1;
        }
        self.keys.push_back(key);
    }

    /// Keeps what a change of the text wrote, until its key comes.
    pub fn save_change(
        &mut self,
        change: WrittenChange<'_>,
        author: Author,
        (hour, time_ns): (Instant, u64),
    ) {
        let Some(source) = ObjectAddress::from_reference(change.object) else {
            return;
        };
        if let Some((insertion, rewrite)) = read_change(&mut self.erased, change, hour, time_ns) {
            self.save_written(Written {
                author,
                source,
                insertion,
                rewrite,
            });
        }
    }

    /// The object that wrote is known: its insertions stay, or go away.
    pub fn settle_author(&mut self, writer: usize, allowed: bool) {
        self.insertions
            .retain_mut(|written| written.author.settle(writer, allowed));
    }

    /// The field is not the one of now any more. The keys that may be for the next one can stay.
    pub fn leave_field(&mut self, keeps_travelling_keys: bool) {
        self.insertions.clear();
        self.erased = None;
        self.keys.retain_mut(|key| {
            key.fields_left = key.fields_left.saturating_add(1);
            keeps_travelling_keys && key.travels
        });
    }

    /// Drops the keys that nothing can confirm any more. A burst of events may still be behind them.
    pub fn forget_old_keys(&mut self, now: Instant) {
        self.keys
            .retain(|key| now.saturating_duration_since(key.hour) <= VALIDITY * 2);
    }

    /// Tells whether a key waits for its letter.
    #[must_use]
    pub fn has_keys(&self) -> bool {
        !self.keys.is_empty()
    }

    /// Tells whether there are keys and insertions that may meet.
    #[must_use]
    pub fn may_meet(&self) -> bool {
        !self.keys.is_empty() && !self.insertions.is_empty()
    }

    /// Takes the next letter that has its key. What came before it is lost.
    pub fn take_next(&mut self, now: Instant) -> Option<ConfirmedLetter> {
        let Some((index_insertion, index_key, insertion)) = self.find_pair() else {
            self.expire(now);
            return None;
        };
        drop(self.keys.drain(..index_key));
        drop(self.insertions.drain(..index_insertion));
        self.lost.keys += u32::try_from(index_key).unwrap_or_default();
        self.lost.insertions += u32::try_from(index_insertion).unwrap_or_default();
        let key = self.keys.pop_front()?;
        let written = self.insertions.pop_front()?;
        Some(ConfirmedLetter {
            character: insertion.character.unwrap_or(key.character),
            cause: key.cause,
            hour: insertion.hour,
            place: insertion.place,
            source: written.source,
        })
    }

    // Tell whether a key without an insertion may have its letter in this place.
    pub(super) fn waits_at(&self, place: &LetterPlace) -> bool {
        self.keys.iter().any(|key| place.fits(key))
    }

    /// Confirms the last key that wrote this letter, and forgets the ones before it.
    pub fn confirm_letter(&mut self, place: &LetterPlace, letter: char) -> Option<ConfirmedLetter> {
        let index = self
            .keys
            .iter()
            .rposition(|key| place.fits(key) && key.writes(letter))?;
        self.lost.keys += u32::try_from(index).unwrap_or_default();
        drop(self.keys.drain(..index));
        let key = self.keys.pop_front()?;
        Some(ConfirmedLetter {
            character: letter,
            cause: key.cause,
            hour: place.hour,
            place: i32::try_from(place.offset).ok()?,
            source: place.source,
        })
    }

    fn save_written(&mut self, written: Written) {
        // Two objects that write the same are not a repetition: one of them may have to stay quiet.
        if self.insertions.back().is_some_and(|last| {
            last.source == written.source
                && repeats(&last.insertion, &written.insertion)
                && is_same_rewrite(last.rewrite, written.rewrite)
        }) {
            return;
        }
        if self.insertions.len() == CAPACITY {
            self.insertions.pop_front();
            self.lost.insertions += 1;
        }
        self.insertions.push_back(written);
    }

    // Compares arrival times before discarding a pair that was handled late.
    fn find_pair(&self) -> Option<(usize, usize, Insertion)> {
        self.insertions
            .iter()
            .enumerate()
            .filter(|(_, written)| written.author == Author::Known)
            .find_map(|(index_insertion, written)| {
                let (index_key, insertion) = written.explained_by(&self.keys)?;
                Some((index_insertion, index_key, insertion))
            })
    }

    // Leave what waited too long.
    fn expire(&mut self, now: Instant) {
        let is_old = |hour: Instant| now.saturating_duration_since(hour) > VALIDITY;
        while self.keys.front().is_some_and(|key| is_old(key.hour)) {
            self.keys.pop_front();
            self.lost.keys += 1;
        }
        while self
            .insertions
            .front()
            .is_some_and(|written| is_old(written.insertion.hour))
        {
            self.insertions.pop_front();
            self.lost.insertions += 1;
        }
    }
}

// The same insertion delivered twice in a moment counts once.
fn repeats(last: &Insertion, next: &Insertion) -> bool {
    next.hour.saturating_duration_since(last.hour) <= REPEATED
        && Insertion {
            hour: last.hour,
            ..*next
        } == *last
}

// Two whole texts begin with the same letter, and what each one has of new tells them apart. The same text
// delivered again has nothing new.
fn is_same_rewrite(last: Option<Insertion>, next: Option<Insertion>) -> bool {
    let what = |rewrite: Insertion| (rewrite.character, rewrite.place);
    next.is_none() || last.map(what) == next.map(what)
}

// A key without anything special.
#[cfg(test)]
pub(super) const fn typed(character: char, cause: u32, hour: Instant) -> TypedKey {
    TypedKey {
        character,
        composed: None,
        cause,
        hour,
        arrival_ns: None,
        travels: false,
        fields_left: 0,
    }
}

#[cfg(test)]
#[path = "pending/test_suite.rs"]
mod test_suite;
