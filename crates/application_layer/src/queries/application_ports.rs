//! The applications that are running, and what they tell.

use std::time::Instant;

use accessible_mirror::Mirror;
use domain::{AccessibleEvent, ReferenceObject};

use super::{LabelApplication, NoticeBus};

/// The events that one batch may have. The others wait for the next one.
pub const EVENTS_PER_BATCH: usize = 64;

/// The applications as the reader knows them.
pub trait Applications {
    /// The copy in memory of what they say.
    fn mirror(&self) -> &Mirror;

    /// How an application names itself, or what it is made with.
    #[must_use]
    fn label_of(&self, bus: &str) -> Option<LabelApplication<'_>>;

    /// Whether an application did not answer a moment ago, and is left alone for now.
    #[must_use]
    fn omitted_item(&self, bus: &str) -> bool;

    /// Whether an application is still being taken in, and will come in [`Self::take_arrival`].
    #[must_use]
    fn is_incorporating(&self, bus: &str) -> bool;

    /// Whether a notice can ask an application something and still leave room for what the user does.
    #[must_use]
    fn has_room_for_notices(&mut self, bus: &str) -> bool;

    /// Takes an application that has come since the last time.
    fn take_arrival(&mut self) -> Option<String>;

    /// Asks for the changes of what is drawn only while a review needs them.
    fn sync_review_subscription(&mut self, active: bool);
}

/// The connection with the applications, which mends itself.
pub trait ApplicationLink {
    type Applications: Applications;
    type Batch: EventBatch;

    /// The applications, to ask them something.
    fn service(&mut self) -> &mut Self::Applications;

    /// The applications, only to look at what is known of them.
    fn service_ref(&self) -> &Self::Applications;

    /// Fills the batch with the events that have come, and tells how many.
    fn populate(&mut self, batch: &mut Self::Batch) -> usize;

    /// Applies the batch to the copy in memory, in the order in which it came.
    fn apply(&mut self, batch: &mut Self::Batch);

    /// Sleeps until an event comes, or until this moment. It may come back before.
    fn wait_until_ready(&self, limit: Instant);

    /// Mends the connection if it is lost and it is time to try. Tells what has changed.
    fn manage(&mut self, now: Instant) -> Option<NoticeBus>;
}

/// The events of one round.
pub trait EventBatch: Default {
    /// What the events tell, in the order in which it matters, and when each one came.
    fn told(&self) -> impl Iterator<Item = (AccessibleEvent<'_>, Instant)>;

    /// The last focus that had no room in its turn, which its application has still to confirm.
    #[must_use]
    fn rescued_focus(&self) -> Option<(ReferenceObject<'_>, Instant)>;

    /// Whether the focus left that object after that moment.
    #[must_use]
    fn handoff_focus_after(&self, object: ReferenceObject<'_>, moment: Instant) -> bool;

    /// When the last event of a full batch came. What is handled is of that moment, and not of now.
    #[must_use]
    fn backlog_clock(&self) -> Option<Instant>;

    /// Whether events that this application may have sent were lost.
    #[must_use]
    fn lost_events_of(&self, bus: &str) -> bool;
}
