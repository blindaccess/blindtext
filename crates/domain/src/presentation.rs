//! pure vocabulary to build segments and describe presentation preferences.

use std::time::Duration;

/// presentation element. References point to data owned by the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SegmentPresentation<'a> {
    TextContent(&'a str),
    Sound(&'a str),
    Pause(Duration),
    ChangeOfSpeech(&'a str),
}

/// dispatch policy of a new presentation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Priority {
    Interrupt,
    Enqueue,
    Replace,
    Removal,
}

/// politeness of a live region when announcing its changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Courtesy {
    Off,
    Cuts,
    Assertive,
}

/// active interaction mode of the reader.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OperatingMode {
    Focus,
    Navigation,
    ReviewFlat,
    Learning,
    PassThrough,
    Sleeping,
}

/// amount of detail when presenting information.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Verbosity {
    Brief,
    Verbose,
}

/// amount of punctuation signs named when reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PunctuationLevel {
    NothingSelected,
    Several,
    TheMajority,
    Everyone,
}

/// How a capital letter is marked when the reader speaks it alone (decision 0108).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum StyleUppercase {
    /// The letter is spoken as is.
    #[default]
    Nothing,
    /// A short high tone plays before the letter.
    Tone,
    /// The word "capital" is spoken before the letter.
    Word,
}

impl StyleUppercase {
    /// The three options, in the order they are listed to the user.
    pub const ALL: [Self; 3] = [Self::Nothing, Self::Tone, Self::Word];
}

/// spoken representation of numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NumberStyle {
    Words,
    Digits,
}
