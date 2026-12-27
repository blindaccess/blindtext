//! Settings of the web pages: reading them when they load and telling the mode of the keys.

/// How the reader tells that the keys of a web page changed their use: from moving through the page to
/// writing in a field, or the other way round.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum WebModeNotice {
    Nothing,
    /// A short tone, which is another one for each mode.
    #[default]
    Tone,
    /// The name of the mode, after what is being said.
    Word,
}

impl WebModeNotice {
    /// The three options, in the order they are listed to the user.
    pub const ALL: [Self; 3] = [Self::Nothing, Self::Tone, Self::Word];
}

/// Selects one of the web settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WebKey {
    SayAllOnLoad,
    /// [`WebModeNotice`].
    ModeNotice,
}

/// A valid value of a web setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WebValue {
    SayAllOnLoad(bool),
    ModeNotice(WebModeNotice),
}

impl WebValue {
    // The setting that the value belongs to.
    pub(crate) const fn key(self) -> WebKey {
        match self {
            Self::SayAllOnLoad(_) => WebKey::SayAllOnLoad,
            Self::ModeNotice(_) => WebKey::ModeNotice,
        }
    }
}
