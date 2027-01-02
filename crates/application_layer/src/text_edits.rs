//! What a key erased, cut or pasted, once the application tells the change of its text.
//!
//! The keys and the changes come through different connections, each one at its own pace. This piece only
//! decides: the time comes as an argument, and the voice is of the caller.

use std::collections::VecDeque;
use std::fmt::Write as _;

use domain::{ChangeText, EditionConfirmed, ObjectAddress, TextFixed};

use crate::typed_letters::{Author, VALIDITY, WrittenChange};

const CAPACITY: usize = 8;
/// The letters after an edition that are remembered.
const TYPED_CAPACITY: usize = 32;
const TEXT_BYTES: usize = 256;
/// How long a key waits for what it changes, as the echo does.
pub const VALIDITY_NS: u64 = VALIDITY.as_secs() * 1_000_000_000;
/// How long a change that two kinds of keys may have made waits for the change of the other one.
const DOUBT_NS: u64 = 250_000_000;
/// The end of a paragraph in Qt, which it also adds where there is none.
const PARAGRAPH_END: char = '\u{2029}';

/// A key that edits the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EditKey {
    pub edition: EditionConfirmed,
    pub cause: u32,
    pub arrival_ns: u64,
    /// Something was selected in the field, so a cut or a deletion surely changed it.
    pub had_selection: bool,
}

/// A letter that was typed while an edition waited for its change.
#[derive(Clone, Copy)]
struct TypedLetter {
    letter: char,
    hour: u64,
}

/// What an application changed in a text. The words are missing if they may not be the ones of the key.
#[derive(Clone, Copy, Debug)]
pub struct EditedPiece {
    hour: u64,
    is_insertion: bool,
    pub words: TextFixed<TEXT_BYTES>,
    /// The object that wrote it, which may become a password before it is said.
    pub source: ObjectAddress,
}

impl EditedPiece {
    /// Reads a change that came at this time. `is_qt` tells if the application is one of Qt.
    pub fn read(
        change: &WrittenChange<'_>,
        hour: u64,
        is_qt: impl FnOnce() -> bool,
    ) -> Option<Self> {
        let is_insertion = change.kind? == ChangeText::Insertion;
        let source = ObjectAddress::from_reference(change.object)?;
        let mut words = TextFixed::new();
        if let Some(text) = change.text {
            let _ = words.write_str(sure_words(text, is_insertion, is_qt));
            words.drop_cut_word();
        }
        let is_something = !words.is_empty() || change.length > 0;
        is_something.then_some(Self {
            hour,
            is_insertion,
            words,
            source,
        })
    }

    // Tell whether a key may have made this change.
    fn confirms(&self, key: EditKey, typed: &VecDeque<TypedLetter>) -> bool {
        let arrival = key.arrival_ns;
        self.is_insertion == (key.edition == EditionConfirmed::Stuck)
            && self.hour >= arrival
            && self.hour - arrival <= VALIDITY_NS
            && !(self.is_insertion && self.may_be_typed(arrival, typed))
    }

    // Tell whether an insertion may be a letter typed after a paste that brought nothing, alone or with
    // the word that the application proposes for it.
    fn may_be_typed(&self, arrival: u64, typed: &VecDeque<TypedLetter>) -> bool {
        let words = self.words.as_str();
        let is_one_letter = words.chars().nth(1).is_none();
        let begins = |letter: char| {
            let first = words.chars().next();
            first.is_some_and(|first| first.to_lowercase().eq(letter.to_lowercase()))
        };
        typed
            .iter()
            .filter(|typed| (arrival..=self.hour).contains(&typed.hour))
            .any(|typed| is_one_letter || begins(typed.letter))
    }
}

// Leave out the words that Qt may have put there by itself.
fn sure_words(text: &str, is_insertion: bool, is_qt: impl FnOnce() -> bool) -> &str {
    let is_ambiguous = if is_insertion {
        text.ends_with(PARAGRAPH_END)
    } else {
        text.len() <= TEXT_BYTES && text.bytes().all(|byte| byte == b' ')
    };
    if is_ambiguous && is_qt() { "" } else { text }
}

/// Which key made a change.
enum Match {
    Key(usize),
    /// Two kinds of keys may have made it, and the change of the other one may still come.
    Doubt,
    Nobody,
}

/// The keys that wait for their change, and the changes that wait for their key.
pub struct TextEdits {
    keys: VecDeque<EditKey>,
    /// The letters that came after them.
    typed: VecDeque<TypedLetter>,
    /// What changed, and who wrote it.
    pieces: VecDeque<(Author, EditedPiece)>,
}

impl Default for TextEdits {
    // Reserve the memory before the first key.
    fn default() -> Self {
        Self {
            keys: VecDeque::with_capacity(CAPACITY),
            typed: VecDeque::with_capacity(TYPED_CAPACITY),
            pieces: VecDeque::with_capacity(CAPACITY),
        }
    }
}

impl TextEdits {
    /// Keeps a key until its change comes.
    pub fn save_key(&mut self, key: EditKey) {
        if self.keys.len() == CAPACITY {
            self.keys.pop_front();
        }
        self.keys.push_back(key);
    }

    /// Notes that a letter was typed after the keys that still wait for their change.
    pub fn note_typing(&mut self, letter: char, hour: u64) {
        if self.keys.is_empty() {
            return;
        }
        if self.typed.len() == TYPED_CAPACITY {
            self.typed.pop_front();
        }
        self.typed.push_back(TypedLetter { letter, hour });
    }

    /// Keeps a change until it is known which key made it.
    pub fn save_piece(&mut self, author: Author, piece: EditedPiece) {
        if self.pieces.len() == CAPACITY {
            self.pieces.pop_front();
        }
        self.pieces.push_back((author, piece));
    }

    /// The object that wrote is known: its changes stay, or go away.
    pub fn settle_author(&mut self, writer: usize, allowed: bool) {
        self.pieces
            .retain_mut(|(author, _)| author.settle(writer, allowed));
    }

    /// Tells whether there are keys and changes that may meet.
    #[must_use]
    pub fn may_meet(&self) -> bool {
        !self.keys.is_empty() && !self.pieces.is_empty()
    }

    /// Takes the next change that has its key. What came before it is left.
    pub fn take_next(&mut self, now: u64) -> Option<(EditKey, EditedPiece)> {
        self.keys
            .retain(|key| now.saturating_sub(key.arrival_ns) <= VALIDITY_NS);
        self.typed
            .retain(|typed| now.saturating_sub(typed.hour) <= VALIDITY_NS);
        self.pieces
            .retain(|(_, piece)| now.saturating_sub(piece.hour) <= VALIDITY_NS);
        let known = (0..self.pieces.len()).filter(|&index| self.pieces[index].0 == Author::Known);
        let mut matches = known.map(|index| (index, self.key_of(index, now)));
        let (piece, Match::Key(key)) = matches.find(|(_, key)| !matches!(key, Match::Nobody))?
        else {
            return None;
        };
        drop(self.pieces.drain(..piece));
        drop(self.keys.drain(..key));
        Some((self.keys.pop_front()?, self.pieces.pop_front()?.1))
    }

    /// Leaves everything, when the field is not the one of now.
    pub fn clear(&mut self) {
        self.keys.clear();
        self.typed.clear();
        self.pieces.clear();
    }

    /// When a change that is in doubt has to be said anyway.
    #[must_use]
    pub fn doubt_ends(&self, now: u64) -> Option<u64> {
        let mut known =
            (0..self.pieces.len()).filter(|&index| self.pieces[index].0 == Author::Known);
        known
            .find(|&index| matches!(self.key_of(index, now), Match::Doubt))
            .map(|index| self.pieces[index].1.hour + DOUBT_NS)
    }

    // The keys and the changes come in the same order. With fewer changes than keys some key changed
    // nothing, as a cut without a selection: the last kind of edition explains the change, and its first
    // key is the one that waits for it.
    fn key_of(&self, index: usize, now: u64) -> Match {
        let piece = &self.pieces[index].1;
        let fits = |&(_, &key): &(usize, &EditKey)| piece.confirms(key, &self.typed);
        let mut fitting = self.keys.iter().enumerate().filter(fits);
        let Some((first, first_key)) = fitting.next() else {
            return Match::Nobody;
        };
        let last_key = fitting
            .clone()
            .next_back()
            .map_or(first_key, |(_, last)| last);
        let kind = last_key.edition;
        if first_key.edition == kind || first_key.had_selection {
            return Match::Key(first);
        }
        let keys = fitting.clone().count() + 1;
        let same_way =
            |(_, other): &&(Author, EditedPiece)| other.is_insertion == piece.is_insertion;
        if self.pieces.iter().skip(index).filter(same_way).count() >= keys {
            return Match::Key(first);
        }
        if now.saturating_sub(piece.hour) < DOUBT_NS {
            return Match::Doubt;
        }
        fitting
            .find(|(_, key)| key.edition == kind)
            .map_or(Match::Nobody, |(place, _)| Match::Key(place))
    }
}

#[cfg(test)]
#[path = "text_edits/test_suite.rs"]
mod test_suite;
