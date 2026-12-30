//! What a key erased, cut or pasted, once the application tells the change of its text.
//!
//! The keys and the changes come through different connections, each one at its own pace. This piece only
//! decides: the time comes as an argument, and the voice is of the caller.

use std::collections::VecDeque;
use std::fmt::Write as _;

use domain::{ChangeText, EditionConfirmed, ObjectAddress, TextFixed};

use crate::typed_letters::{Author, VALIDITY, WrittenChange};

const CAPACITY: usize = 8;
const TEXT_BYTES: usize = 256;
/// How long a key waits for what it changes, as the echo does.
pub const VALIDITY_NS: u64 = VALIDITY.as_secs() * 1_000_000_000;
/// The end of a paragraph in Qt, which it also adds where there is none.
const PARAGRAPH_END: char = '\u{2029}';

/// A key that edits the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EditKey {
    pub edition: EditionConfirmed,
    pub cause: u32,
    pub arrival_ns: u64,
}

/// A key that waits for its change.
#[derive(Clone, Copy)]
struct WaitingKey {
    key: EditKey,
    /// When the first letter after it was typed.
    typed_ns: Option<u64>,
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
    fn confirms(&self, waiting: WaitingKey) -> bool {
        let arrival = waiting.key.arrival_ns;
        self.is_insertion == (waiting.key.edition == EditionConfirmed::Stuck)
            && self.hour >= arrival
            && self.hour - arrival <= VALIDITY_NS
            && !(self.is_insertion && self.may_be_typed(waiting.typed_ns))
    }

    // Tell whether an insertion may be a letter typed after a paste that brought nothing.
    fn may_be_typed(&self, typed_ns: Option<u64>) -> bool {
        let is_one_letter = self.words.as_str().chars().nth(1).is_none();
        is_one_letter && typed_ns.is_some_and(|typed| self.hour >= typed)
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

/// The keys that wait for their change, and the changes that wait for their key.
pub struct TextEdits {
    keys: VecDeque<WaitingKey>,
    /// What changed, and who wrote it.
    pieces: VecDeque<(Author, EditedPiece)>,
}

impl Default for TextEdits {
    // Reserve the memory before the first key.
    fn default() -> Self {
        Self {
            keys: VecDeque::with_capacity(CAPACITY),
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
        self.keys.push_back(WaitingKey {
            key,
            typed_ns: None,
        });
    }

    /// Notes that a letter was typed after the keys that still wait for their change.
    pub fn note_typing(&mut self, hour: u64) {
        for waiting in &mut self.keys {
            waiting.typed_ns.get_or_insert(hour);
        }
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
            .retain(|waiting| now.saturating_sub(waiting.key.arrival_ns) <= VALIDITY_NS);
        self.pieces
            .retain(|(_, piece)| now.saturating_sub(piece.hour) <= VALIDITY_NS);
        let (piece, key) = self
            .pieces
            .iter()
            .enumerate()
            .filter(|(_, (author, _))| *author == Author::Known)
            .find_map(|(index, (_, piece))| Some((index, self.key_of(piece)?)))?;
        drop(self.pieces.drain(..piece));
        drop(self.keys.drain(..key));
        Some((self.keys.pop_front()?.key, self.pieces.pop_front()?.1))
    }

    /// Leaves everything, when the field is not the one of now.
    pub fn clear(&mut self) {
        self.keys.clear();
        self.pieces.clear();
    }

    // The last kind of edition explains a change, and its first key is the one that waits for it.
    fn key_of(&self, piece: &EditedPiece) -> Option<usize> {
        let mut fitting = self.keys.iter().filter(|&&waiting| piece.confirms(waiting));
        let kind = fitting.next_back()?.key.edition;
        self.keys
            .iter()
            .position(|&waiting| waiting.key.edition == kind && piece.confirms(waiting))
    }
}

#[cfg(test)]
#[path = "text_edits/test_suite.rs"]
mod test_suite;
