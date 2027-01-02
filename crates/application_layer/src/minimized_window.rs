//! Whether the window that had the focus was minimized or restored.

use std::collections::VecDeque;

use accessible_mirror::Mirror;
use domain::{AccessibleEvent, Happening, ObjectId, State, WindowChange, is_role_window};

/// How many minimized windows are remembered. The oldest one leaves its place.
const CAPACITY: usize = 32;

/// The minimized windows, to know them when they come back, and what has not been said of them.
#[derive(Debug, Default)]
pub struct MinimizedWindow {
    minimized: VecDeque<ObjectId>,
    pending: VecDeque<(ObjectId, bool)>,
}

impl MinimizedWindow {
    /// Tells whether no event matters, because nothing had the focus and nothing is minimized.
    #[must_use]
    pub fn is_idle(&self, focused: Option<ObjectId>) -> bool {
        focused.is_none() && self.minimized.is_empty()
    }

    /// Takes an event that may be of the window that had the focus.
    pub fn observe(
        &mut self,
        event: &AccessibleEvent<'_>,
        mirror: &Mirror,
        focused: Option<ObjectId>,
    ) {
        let Some(minimized) = window_change(event) else {
            return;
        };
        let window = mirror.id_of(event.source.sender, event.source.path);
        let window = window.filter(|&window| {
            let view = mirror.accessible_object(window);
            view.is_some_and(|view| is_role_window(view.role))
        });
        if let Some(window) = window {
            self.note(focused, window, minimized);
        }
    }

    /// Takes the window whose state has to be said, and whether it is minimized.
    pub fn take(&mut self) -> Option<(ObjectId, bool)> {
        self.pending.pop_front()
    }

    // Remembers a minimized window to recognize its restore.
    fn note(&mut self, focused: Option<ObjectId>, window: ObjectId, minimized: bool) {
        let place = self.minimized.iter().position(|known| *known == window);
        match place {
            None if minimized && focused == Some(window) => {
                if self.minimized.len() == CAPACITY {
                    self.minimized.pop_front();
                }
                self.minimized.push_back(window);
            }
            Some(place) if !minimized => {
                self.minimized.remove(place);
            }
            _ => return,
        }
        self.pending.push_back((window, minimized));
    }
}

// Accepts both the window signal and the change of the iconified bit.
fn window_change(event: &AccessibleEvent<'_>) -> Option<bool> {
    match event.what {
        Happening::Window(WindowChange::Minimized, _) => Some(true),
        Happening::Window(WindowChange::Restored, _) => Some(false),
        Happening::State {
            state: State::Minimized,
            is_on,
        } => Some(is_on),
        _ => None,
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    // Only the window that had the focus is told, once when it goes and once when it comes back.
    #[test]
    fn a_window_is_told_when_it_goes_and_when_it_comes_back() {
        let [window, other] = [1, 2].map(|id| ObjectId::new(id).unwrap());
        let mut minimized = MinimizedWindow::default();
        assert!(minimized.is_idle(None) && !minimized.is_idle(Some(window)));
        minimized.note(Some(window), other, true);
        minimized.note(Some(window), window, false);
        assert_eq!(minimized.take(), None);
        minimized.note(Some(window), window, true);
        assert_eq!(minimized.take(), Some((window, true)));
        minimized.note(Some(window), window, true);
        assert_eq!(minimized.take(), None);
        assert!(!minimized.is_idle(None));
        minimized.note(None, window, false);
        assert_eq!(minimized.take(), Some((window, false)));
        assert!(minimized.is_idle(None));
    }

    // Each window that was minimized is told when it comes back, whatever the order is.
    #[test]
    fn two_minimized_windows_are_told_apart() {
        let windows = [1, 2].map(|id| ObjectId::new(id).unwrap());
        let mut minimized = MinimizedWindow::default();
        for is_gone in [true, false] {
            for window in windows {
                // the signal of the window and the change of its state say the same
                for _ in 0..2 {
                    minimized.note(Some(window), window, is_gone);
                }
                assert_eq!(minimized.take(), Some((window, is_gone)));
                assert_eq!(minimized.take(), None);
            }
        }
        for id in 1..=40 {
            let window = ObjectId::new(id);
            minimized.note(window, window.unwrap(), true);
        }
        assert_eq!(minimized.minimized.len(), CAPACITY);
    }
}
