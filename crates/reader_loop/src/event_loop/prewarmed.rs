//! mirror prewarm on activation or creation of a window (f06.035, f18.028).
//!
//! when the batch brings a `window:activate`, the loop starts a focus batch on the activated
//! window's object and advances it without blocking while the first key arrives. it says nothing:
//! it only keeps the mirror up to date. it does not walk the mirror to find the focused object:
//! that would cost O(n) on the core thread just as the focus is about to arrive, and with large
//! mirrors it is milliseconds.
//!
//! the focus wins: if a focus arrives while a prewarm is running, the prewarm is cancelled and the
//! batch restarts for the focus. the prewarm does not delay or cut the voice either: it is one more
//! batch, with the same storage reuse as the focus one. a created window takes advantage of that
//! same batch if it is free after handling the focus and the activation.

use crate::applications::BatchFocus;
use application_layer::{
    prepared_windows::{FocusCount, PreparedWindows, WindowEvent},
    queries::{CardQueries, EventBatch, StateBatchFocus},
};
use domain::{Happening, WindowChange};

use super::ReaderLoop;

/// the window that is prepared and its question, which reuses the storage of the focus one.
#[derive(Default)]
pub(super) struct Prewarm {
    batch: Option<BatchFocus>,
    /// `--no-warmup` turns it off to compare.
    pub(super) is_disabled: bool,
    pub(super) windows: PreparedWindows,
    /// the focus in progress, to compare with and without prewarm.
    count: FocusCount,
}

impl ReaderLoop {
    /// keeps the last windows of the batch without reserving memory.
    pub(super) fn note_windows_for_preheat(&mut self) {
        let windows = &mut self.prewarm.windows;
        windows.start_batch();
        for (event, _) in self.verification_batch.told() {
            let Happening::Window(change, title) = event.what else {
                continue;
            };
            let change = match change {
                WindowChange::Created => WindowEvent::Created,
                WindowChange::Activated => WindowEvent::Activated {
                    title: title.read().unwrap_or_default(),
                },
                WindowChange::Deactivated | WindowChange::Closed => WindowEvent::Left,
                WindowChange::Destroyed => WindowEvent::Destroyed,
                WindowChange::Minimized | WindowChange::Restored => continue,
            };
            windows.note(event.source, change);
        }
    }

    /// starts the prewarm if a window arrived and there is no focus batch in progress, whose result is
    /// what is said.
    pub(super) fn start_prewarmed(&mut self) {
        let is_preparing = self.prewarm.batch.is_some();
        let Some(window) = self.prewarm.windows.take_next(is_preparing) else {
            return;
        };
        if self.prewarm.is_disabled || self.details.pending.is_some() {
            return;
        }
        // a new window replaces the previous window's prewarm, without counting it as cancelled
        self.release_prewarmed();
        // walking the mirror to find the focused one costs O(n) just when the focus is about to
        // arrive.
        let window = window.as_reference();
        let Some(batch) = self.take_batch(window.sender, window.file_path) else {
            return;
        };
        self.prewarm.batch = Some(batch);
        self.counters.warmed_started += 1;
    }

    /// advances the prewarm without blocking; on finishing it counts whether it was complete.
    pub(super) fn advance_prewarmed(&mut self) {
        let Some(mut batch) = self.prewarm.batch.take() else {
            return;
        };
        match self.live.service().advance_batch_focus(&mut batch) {
            Ok(StateBatchFocus::InProgress) => self.prewarm.batch = Some(batch),
            Ok(StateBatchFocus::Completed(outcome)) => {
                if outcome.complete_item && outcome.expired_items == 0 {
                    self.counters.warmed_complete += 1;
                    self.prewarm.count.note_prepared();
                }
                self.details.free = Some(batch);
            }
            Err(_) => self.details.free = Some(batch),
        }
    }

    /// releases the prewarm in progress: it is discarded or replaced by another window. tells whether
    /// there was one.
    pub(super) fn release_prewarmed(&mut self) -> bool {
        let Some(mut batch) = self.prewarm.batch.take() else {
            return false;
        };
        self.live.service().cancel_batch_focus(&mut batch);
        self.details.free = Some(batch);
        true
    }

    /// a focus wins: cancels the prewarm in progress and counts it.
    pub(super) fn cancel_prewarmed_per_focus(&mut self) {
        self.counters.warmed_cancelled += u32::from(self.release_prewarmed());
    }

    /// opens the count of the starting focus: whether it came from a complete prewarm.
    pub(super) fn open_count_focus(&mut self) {
        self.close_count_focus();
        self.prewarm.count.open();
    }

    /// the focus in progress said its second part.
    pub(super) const fn mark_second_said(&mut self) {
        self.prewarm.count.note_second();
    }

    /// closes the count of the previous focus: complete in the first part if there was no second.
    pub(super) fn close_count_focus(&mut self) {
        let Some(focus) = self.prewarm.count.close() else {
            return;
        };
        let counters = &mut self.counters;
        let (all, whole) = if focus.was_prepared {
            (
                &mut counters.focuses_after_prewarmed,
                &mut counters.focuses_after_prewarmed_first_time,
            )
        } else {
            (
                &mut counters.focuses_without_prewarmed,
                &mut counters.focuses_without_prewarmed_first_time,
            )
        };
        *all += 1;
        *whole += u32::from(focus.was_whole);
    }
}
