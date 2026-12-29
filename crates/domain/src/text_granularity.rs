//! How much of a text is read at once.

/// The unit of a text that is asked to an application.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TextGranularity {
    Character,
    Word,
    Sentence,
    Line,
}
