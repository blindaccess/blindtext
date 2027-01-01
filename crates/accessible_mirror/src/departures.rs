//! The objects that went away when they had a private role, or may have had it.
//!
//! What an object said before it left may still be waiting to be spoken, as the parts of a notice.

use std::collections::VecDeque;
use std::hash::{DefaultHasher, Hash, Hasher};

/// Private objects that are remembered after they go away.
const REMEMBERED: usize = 32;

/// The marks of the last private objects that went away.
#[derive(Debug, Default)]
pub struct Departures {
    /// How many questions have been numbered.
    questions: u64,
    /// The mark of each object, with the last question of when it was private.
    private: VecDeque<(u64, u64)>,
    /// The last question of when any forgotten object was private.
    forgotten: Option<u64>,
}

impl Departures {
    // Give the number of a new question.
    pub(super) const fn new_question(&mut self) -> u64 {
        // no session asks so many that this number goes round
        self.questions += 1;
        self.questions
    }

    // The number of the last question.
    pub(super) const fn last_question(&self) -> u64 {
        self.questions
    }

    // Remember an object that was private until a question. The oldest one makes room for it.
    pub(super) fn note(&mut self, bus: &str, path: &[u8], until: u64) {
        if self.private.len() == REMEMBERED {
            let oldest = self.private.pop_front().map(|(_, until)| until);
            self.forgotten = self.forgotten.max(oldest);
        }
        self.private.push_back((mark_of(bus, path), until));
    }

    // Tell whether an object that left may have been private after a question about it.
    pub(super) fn was_private(&self, question: u64, bus: &str, path: &str) -> bool {
        let mark = mark_of(bus, path.as_bytes());
        self.forgotten.is_some_and(|until| question <= until)
            || self
                .private
                .iter()
                .any(|(other, until)| *other == mark && question <= *until)
    }
}

// A number for an object that is not in the mirror any more.
fn mark_of(bus: &str, path: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    (bus, path).hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
impl Departures {
    // Go on as after a long session.
    pub(super) const fn skip_to(&mut self, questions: u64) {
        self.questions = questions;
    }
}
