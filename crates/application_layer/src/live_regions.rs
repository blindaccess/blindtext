//! What the live regions of a page say: what is new in each change, in which order and only once.
//!
//! These pieces only decide. The questions to the application, what is known of its objects and the clock
//! come as arguments, and the voice is of the caller.

mod arrivals;
mod notice_history;
mod page_watch;
mod rewrites;
mod silences;
mod turns;

pub use arrivals::Arrivals;
pub use notice_history::{Notice, NoticeHistory};
pub use page_watch::{PageWatch, is_too_old};
pub use rewrites::{NewParts, Rewrites, new_changes};
pub use silences::Silences;
pub use turns::{CAPACITY, Stage, Turn, free_turn, next_turn, page_orders};

use std::time::Instant;

use domain::{LiveChange, LivePoliteness, ObjectId, ReferenceObject};

use crate::waiting_speech::NoticeText;

/// More objects than these inside a text do not fit in a brief phrase.
pub const MAXIMUM_EMBEDDED: usize = 8;

/// The object that reports a change, with its kind and its content.
pub type Change<'a> = (ReferenceObject<'a>, LiveChange, ChangedContent<'a>);

/// What a change brings.
#[derive(Clone, Copy, Debug)]
pub enum ChangedContent<'a> {
    /// The words, and where they are in the text of the emitter.
    Text(&'a str, i32),
    Child(ReferenceObject<'a>),
    /// The emitter itself appeared as an alert, the only sign that Firefox gives of it.
    Alert,
}

/// What a change says.
#[derive(Clone, Copy)]
pub struct ReadyRegion {
    /// The object that reports the change.
    pub region: ObjectId,
    /// The object that has these words: the one before, or one that was added to it.
    pub part: ObjectId,
    pub politeness: LivePoliteness,
    pub text: NoticeText,
    /// When the change came.
    pub arrival: Instant,
    /// The objects inside the part whose words are among these.
    pub expansion: Option<Expansion>,
}

/// The words of a part that came from the objects inside it.
#[derive(Clone, Copy)]
pub struct Expansion {
    pub objects: [Option<ObjectId>; MAXIMUM_EMBEDDED],
    /// What the part says by itself.
    pub own: NoticeText,
}
