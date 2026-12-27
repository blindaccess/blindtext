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

use std::fmt::Write as _;

use domain::TextFixed;
use infrastructure_atspi::input_event::ReferenceObject;
use infrastructure_atspi::service::StateBatchFocus;

use super::{CAPACITY_PREWARMED, ReaderLoop};

/// `true` if the event is the activation of a window: `window:activate`.
pub(super) fn is_activation(class_kind: &str, value_type: &str) -> bool {
    class_kind == "Window" && value_type == "Activate"
}

/// a prewarm starts only if enabled, there is a window, and no focus batch is in progress. the
/// focus batch always wins: its result is what is said.
pub(super) const fn must_start(
    enabled: bool,
    there_is_window: bool,
    batch_focus_in_progress: bool,
) -> bool {
    enabled && there_is_window && !batch_focus_in_progress
}

/// a focus cancels the prewarm in progress.
pub(super) const fn must_cancel_per_focus(
    there_is_focus: bool,
    prewarmed_in_progress: bool,
) -> bool {
    there_is_focus && prewarmed_in_progress
}

/// the window's bus and path to prepare, copied into fixed buffers.
pub(super) struct ReferenceWindow {
    bus: TextFixed<{ CAPACITY_PREWARMED }>,
    file_path: TextFixed<{ CAPACITY_PREWARMED }>,
}

impl ReferenceWindow {
    fn new_instance(bus: &str, file_path: &str) -> Option<Self> {
        if bus.is_empty() || file_path.is_empty() {
            return None;
        }
        let mut pane = Self {
            bus: TextFixed::new_item(),
            file_path: TextFixed::new_item(),
        };
        // The fixed buffers never return an error.
        let _ = pane.bus.write_str(bus);
        let _ = pane.file_path.write_str(file_path);
        (!pane.bus.trimmed() && !pane.file_path.trimmed()).then_some(pane)
    }

    /// the window's bus.
    pub(super) fn bus(&self) -> &str {
        self.bus.as_str()
    }

    /// the window's path.
    pub(super) fn file_path(&self) -> &str {
        self.file_path.as_str()
    }
}

/// the batch's candidates to prepare the mirror and, if there was an activation, to announce the
/// window.
#[derive(Default)]
pub(super) struct WindowsForPreheat {
    pub(super) window_title: TextFixed<{ super::CAPACITY_REFERENCE }>,
    pub(super) activated: Option<ReferenceWindow>,
    /// the last activated window, which the prewarm does not consume: the window-title reading uses
    /// it.
    pub(super) foreground: Option<ReferenceWindow>,
    newly_created: Option<ReferenceWindow>,
}

impl WindowsForPreheat {
    // Forget a window that has left, if it is the last one that was activated.
    fn leave(&mut self, window: ReferenceObject<'_>) {
        let is_it = |known: &mut ReferenceWindow| {
            (known.bus.as_str(), known.file_path.as_str()) == (window.sender, window.file_path)
        };
        self.foreground.take_if(is_it);
        self.activated.take_if(is_it);
    }
}

/// the focus in progress and whether the next focus arrives after a complete prewarm.
#[derive(Default)]
pub(super) struct CountFocuses {
    pub(super) navigation_target: Option<FocusCount>,
    pub(super) next_after_prewarmed: bool,
}

/// the focus data in progress to compare with and without prewarm.
pub(super) struct FocusCount {
    after_prewarmed: bool,
    said_second: bool,
}

impl ReaderLoop {
    /// keeps the last candidates without reserving memory or preparing already-destroyed windows.
    pub(super) fn note_windows_for_preheat(&mut self) {
        let mut creation = None;
        for (input_event, _, _) in self.verification_batch.displayable_with_time() {
            match (input_event.class_kind, input_event.value_type) {
                ("Window", "Create") => creation = Some(input_event.accessible_object),
                ("Window", value @ ("Deactivate" | "Close" | "Destroy")) => {
                    // a window may be created, activated and destroyed in the same batch
                    let window = input_event.accessible_object;
                    creation = creation.filter(|new| value != "Destroy" || *new != window);
                    self.windows_for_preheat.leave(window);
                }
                (class_kind, value_type) if is_activation(class_kind, value_type) => {
                    let (bus, file_path) = (
                        input_event.accessible_object.sender,
                        input_event.accessible_object.file_path,
                    );
                    // Preserve the event title while the frame enters the mirror.
                    let title = &mut self.windows_for_preheat.window_title;
                    title.clear();
                    let _ = title.write_str(input_event.text_of_value().unwrap_or_default());
                    self.windows_for_preheat.activated =
                        ReferenceWindow::new_instance(bus, file_path);
                    self.windows_for_preheat.foreground =
                        ReferenceWindow::new_instance(bus, file_path);
                }
                _ => {}
            }
        }
        self.windows_for_preheat.newly_created = creation.and_then(|accessible_object| {
            ReferenceWindow::new_instance(accessible_object.sender, accessible_object.file_path)
        });
    }

    /// starts the prewarm if a window arrived and there is no focus batch in progress.
    pub(super) fn start_prewarmed(&mut self) {
        let panes = &mut self.windows_for_preheat;
        let creation = panes
            .newly_created
            .take()
            .filter(|_| self.prewarmed.is_none());
        let Some(pane) = panes.activated.take().or(creation) else {
            return;
        };
        if !must_start(self.prewarmed_enabled, true, self.batch.is_some()) {
            return;
        }
        // walking the mirror to find the focused one costs O(n) just when the focus is about to
        // arrive.
        let (bus, file_path) = (pane.bus.as_str(), pane.file_path.as_str());
        // a new window replaces the previous window's prewarm, without counting it as cancelled
        self.release_prewarmed();
        let Some(batch) = self.take_batch(bus, file_path) else {
            return;
        };
        self.prewarmed = Some(batch);
        self.counters.warmed_started += 1;
    }

    /// advances the prewarm without blocking; on finishing it counts whether it was complete.
    pub(super) fn advance_prewarmed(&mut self) {
        let Some(mut batch) = self.prewarmed.take() else {
            return;
        };
        match self.live.service().advance_batch_focus(&mut batch) {
            Ok(StateBatchFocus::InProgress) => self.prewarmed = Some(batch),
            Ok(StateBatchFocus::Completed(outcome)) => {
                if outcome.complete_item && outcome.expired_items == 0 {
                    self.counters.warmed_complete += 1;
                    self.count_value.next_after_prewarmed = true;
                }
                self.batch_free = Some(batch);
            }
            Err(_) => self.batch_free = Some(batch),
        }
    }

    /// releases the prewarm in progress without counting it: it is discarded or replaced by another
    /// window.
    pub(super) fn release_prewarmed(&mut self) {
        let Some(mut batch) = self.prewarmed.take() else {
            return;
        };
        self.live.service().cancel_batch_focus(&mut batch);
        self.batch_free = Some(batch);
    }

    /// a focus wins: cancels the prewarm in progress and counts it.
    pub(super) fn cancel_prewarmed_per_focus(&mut self) {
        if !must_cancel_per_focus(true, self.prewarmed.is_some()) {
            return;
        }
        self.release_prewarmed();
        self.counters.warmed_cancelled += 1;
    }

    /// opens the count of the starting focus: whether it came from a complete prewarm.
    pub(super) fn open_count_focus(&mut self) {
        self.close_count_focus();
        self.count_value.navigation_target = Some(FocusCount {
            after_prewarmed: self.count_value.next_after_prewarmed,
            said_second: false,
        });
        self.count_value.next_after_prewarmed = false;
    }

    /// the focus in progress said its second part.
    pub(super) fn mark_second_said(&mut self) {
        if let Some(navigation_target) = &mut self.count_value.navigation_target {
            navigation_target.said_second = true;
        }
    }

    /// closes the count of the previous focus: complete in the first part if there was no second.
    pub(super) fn close_count_focus(&mut self) {
        let Some(navigation_target) = self.count_value.navigation_target.take() else {
            return;
        };
        if navigation_target.after_prewarmed {
            self.counters.focuses_after_prewarmed += 1;
            if !navigation_target.said_second {
                self.counters.focuses_after_prewarmed_first_time += 1;
            }
        } else {
            self.counters.focuses_without_prewarmed += 1;
            if !navigation_target.said_second {
                self.counters.focuses_without_prewarmed_first_time += 1;
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::{is_activation, must_cancel_per_focus, must_start};

    #[test]
    fn preheats_only_without_active_focus_batch() {
        assert!(must_start(true, true, false));
        assert!(!must_start(true, true, true), "el lote de foco manda");
        assert!(
            !must_start(true, false, false),
            "sin activación no hay precalentado"
        );
        assert!(
            !must_start(false, true, false),
            "--sin-precalentado lo apaga"
        );
    }

    #[test]
    fn focus_cancels_in_progress_prewarm() {
        assert!(must_cancel_per_focus(true, true));
        assert!(!must_cancel_per_focus(true, false));
        assert!(!must_cancel_per_focus(false, true));
    }

    #[test]
    fn activation_identifies_the_activated_window() {
        assert!(is_activation("Window", "Activate"));
        assert!(!is_activation("Window", "Deactivate"));
        assert!(!is_activation("Object", "StateChanged"));
    }
}
