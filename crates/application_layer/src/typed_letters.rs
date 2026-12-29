//! Which letters the user typed and the application wrote, so that only those are said.
//!
//! The keys come from the keyboard and the changes of the text from the application, each one at its own
//! pace. These pieces only decide: the questions, the voice and the clock are of the caller.

mod fragment;
mod late;
mod pending;
mod typed_over;
mod written_change;

pub use fragment::FragmentQuestion;
pub use late::LateLetters;
pub use pending::{Author, LostLetters, PendingLetters, TypedKey};
pub use typed_over::{LetterPlace, LetterPlaces};
pub use written_change::WrittenChange;

use std::time::{Duration, Instant};

use domain::ObjectAddress;

/// How long a key waits for its letter. A browser in an old computer takes more than a second.
pub const VALIDITY: Duration = Duration::from_secs(3);

/// A letter of a key that the application wrote.
#[derive(Clone, Copy, Debug)]
pub struct ConfirmedLetter {
    pub character: char,
    /// The cause of its key.
    pub cause: u32,
    pub hour: Instant,
    /// Where the letter is, in the text of its source.
    pub place: i32,
    pub source: ObjectAddress,
}
