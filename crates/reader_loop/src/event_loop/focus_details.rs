//! The questions about a focus after its name was said.

use crate::applications::BatchFocus;
use application_layer::{queries::CardQueries, two_times::TwoTimes};

use super::ReaderLoop;
use super::batch::PendingBatch;

/// The questions about the details of the focus, whose answers are said after its name.
#[derive(Default)]
pub(super) struct FocusDetails {
    /// Which focus leads, and which second time it waits for.
    pub(super) turns: TwoTimes,
    /// The batch in progress and what has to be remembered to say its second time.
    pub(super) pending: Option<PendingBatch>,
    /// The last closed batch, with its storage, to reuse it for the next focus.
    pub(super) free: Option<BatchFocus>,
}

impl ReaderLoop {
    /// cancels the pending batch: its second part no longer applies.
    pub(super) fn discard_batch(&mut self) {
        let Some(mut pending) = self.details.pending.take() else {
            return;
        };
        self.counters.batches_cancelled += 1;
        self.announcement.relations.cancel(self.desk.live.service());
        self.announcement.relations.clean_up();
        self.desk
            .live
            .service()
            .cancel_batch_focus(&mut pending.batch);
        self.details.turns.batch_discarded();
        self.details.free = Some(pending.batch);
    }
}
