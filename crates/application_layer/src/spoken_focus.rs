//! What the user last heard of the focus, and whether it has to be said again.
//!
//! The desktop delivers focuses of its own between two of the same control, and leaves and returns to a
//! window in one movement. This piece only decides: the windows, the ancestors and the time come as
//! arguments.

mod ancestors;

pub use ancestors::{AncestorChain, FocusAncestors};

use std::time::{Duration, Instant};

use domain::{ObjectId, forgets_announcement, repeats_focus};

/// How long the desktop takes to hand a window over: it leaves and activates the same one, or activates a
/// frame of its own and goes back, in one movement. Measured when a window opens, it takes fourteen
/// milliseconds; a user who changes of window takes much longer, with a key and a choice in between.
const LONGEST_HANDOFF: Duration = Duration::from_millis(150);

/// The object that has the focus and its window, which may be the object itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FocusPlace {
    pub window: ObjectId,
    pub object: ObjectId,
    pub is_window: bool,
}

/// How a focus compares with what was last said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusReturn {
    New,
    /// The user has just heard it, and knows the same ancestors as then.
    Heard,
    /// It is the same one, but something cut it before the user heard it.
    Unheard,
}

/// The last focus that was said, and the window that the user left.
#[derive(Debug)]
pub struct SpokenFocus {
    /// The last one that was not a window.
    place: Option<FocusPlace>,
    /// The ancestors that were known by then, for the return from a frame of the desktop.
    said_ancestors: AncestorChain,
    /// What is around the focus, and what of it the user knows now.
    pub ancestors: FocusAncestors,
    said_at: Instant,
    /// Another focus cut it before its end, or the user went through the window switcher.
    is_cut: bool,
    /// The window that was left and when, while no other one is activated.
    left: Option<(ObjectId, Instant)>,
}

impl SpokenFocus {
    /// Nothing has been said yet.
    #[must_use]
    pub fn starting(now: Instant) -> Self {
        Self {
            place: None,
            said_ancestors: AncestorChain::default(),
            ancestors: FocusAncestors::default(),
            said_at: now,
            is_cut: false,
            left: None,
        }
    }

    /// The last focus that was said.
    #[must_use]
    pub const fn place(&self) -> Option<FocusPlace> {
        self.place
    }

    /// The window that the user left, while no other one is activated.
    #[must_use]
    pub fn left_window(&self) -> Option<ObjectId> {
        self.left.map(|(window, _)| window)
    }

    /// Remembers what was said, so as not to repeat it. A window does not take the place of the control:
    /// the focus that returns to it after a frame of the desktop finds it here.
    pub const fn remember(&mut self, focus: FocusPlace, now: Instant) {
        if focus.is_window {
            return;
        }
        self.place = Some(focus);
        self.said_ancestors = *self.ancestors.known();
        self.said_at = now;
        self.is_cut = false;
    }

    /// Learns the window of the last object, which was not known when it was said.
    pub fn correct_window(&mut self, focus: FocusPlace) {
        if let Some(place) = self.place.as_mut()
            && place.object == focus.object
            && !focus.is_window
        {
            place.window = focus.window;
        }
    }

    /// The user may not have heard it whole.
    pub const fn note_cut(&mut self) {
        self.is_cut = true;
    }

    /// Compares a focus with what was last said, and goes back to it if it is the same.
    pub fn meet(&mut self, focus: FocusPlace) -> FocusReturn {
        let last = self.place.map(|last| (last.window, last.object));
        if !repeats_focus(last, (focus.window, focus.object, focus.is_window)) {
            FocusReturn::New
        } else if self.is_cut {
            FocusReturn::Unheard
        } else {
            self.ancestors.know(self.said_ancestors);
            FocusReturn::Heard
        }
    }

    /// Follows the windows that were activated and left, each one with its time. Tells whether the user
    /// went somewhere else and came back, so that everything is said as the first time.
    pub fn follow_windows(
        &mut self,
        activated: Option<(ObjectId, Instant)>,
        mut left: Option<(ObjectId, Instant)>,
    ) -> bool {
        let mut is_forgotten = false;
        if let Some((window, now)) = activated {
            if let Some(previous) = left.take_if(|(_, when)| *when <= now) {
                self.left = Some(previous);
            }
            is_forgotten = self.is_over(window, now);
            self.left = None;
        }
        if is_forgotten {
            self.forget();
        }
        self.left = left.or(self.left);
        is_forgotten
    }

    /// Leaves the window that was left, whose return may have been lost. Tells whether there was one.
    pub const fn take_left_window(&mut self) -> bool {
        self.left.take().is_some()
    }

    /// Forgets what was said: the next focus is new, with everything around it.
    pub fn forget(&mut self) {
        self.place = None;
        self.ancestors = FocusAncestors::default();
    }

    // Tell whether the activation of a window makes the last focus old.
    fn is_over(&self, window: ObjectId, now: Instant) -> bool {
        let (was_left, since) = match self.left {
            Some((left, when)) if left == window => (true, when),
            _ => (false, self.said_at),
        };
        let is_handoff = now.saturating_duration_since(since) <= LONGEST_HANDOFF;
        let last = self.place.map(|last| last.window);
        forgets_announcement(last, window, was_left, is_handoff)
    }
}

#[cfg(test)]
#[path = "spoken_focus/test_suite.rs"]
mod test_suite;
