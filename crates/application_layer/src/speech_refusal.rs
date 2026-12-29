//! Why the voice did not take a phrase, without the engine that refused it.

use std::error::Error;

/// What the reader can do about a phrase that the voice did not take.
#[derive(Debug, thiserror::Error)]
pub enum SpeechRefusal {
    /// The voice has no room now. The phrase may wait for it.
    #[error("voice.no_room")]
    NoRoom,
    /// No engine can say this text, so it is not tried again.
    #[error("voice.unsayable")]
    Unsayable,
    /// The voice does not work.
    #[error(transparent)]
    Failed(Box<dyn Error + Send + Sync>),
}
