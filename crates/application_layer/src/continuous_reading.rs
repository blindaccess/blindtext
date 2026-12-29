//! Where a continuous reading is, what comes next and what to do when a text does not come.
//!
//! The caller asks the application for the texts and gives them to the voice. Nothing here waits.

mod course;
mod page_lines;
mod sounded_parts;
mod text_place;
mod written_part;

pub use course::{Heard, ReadingCourse};
pub use page_lines::PageLines;
pub use text_place::{NextStep, Piece, Received, ReceivedText, TextPlace, TextQuestion};
pub use written_part::{Style, write_part};

/// What became of the phrase that a reading waits for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EndOfWait {
    /// It started or had no sound, so the reading goes on.
    Finished,
    /// The voice could not say it.
    Failed,
    /// A notice took its place, so it is said again.
    LeftOut,
}
