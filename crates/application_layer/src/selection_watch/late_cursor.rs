//! A cursor that moves after its selection may change what the application answers about it.

use std::time::{Duration, Instant};

/// How long after its selection the cursor can come. They usually take a tenth of a millisecond.
const LATE_CURSOR: Duration = Duration::from_millis(50);

/// The last selection whose cursor has not moved yet.
#[derive(Default)]
pub struct LateCursor {
    selected: Option<Instant>,
}

impl LateCursor {
    /// Tells whether a selection still waits for its cursor.
    #[must_use]
    pub const fn is_awaited(&self) -> bool {
        self.selected.is_some()
    }

    /// Tells whether the last answer about the selection is in doubt, because the cursor moved after it
    /// in a batch without a new selection. With a known selection, any movement may have ended it.
    pub fn makes_doubtful(
        &mut self,
        selected: Option<Instant>,
        moved: Option<Instant>,
        is_known: bool,
    ) -> bool {
        let Some(moved) = moved else {
            self.selected = selected.or(self.selected);
            return false;
        };
        let before = self.selected.take();
        let is_late =
            before.is_some_and(|hour| moved.saturating_duration_since(hour) < LATE_CURSOR);
        selected.is_none() && (is_late || is_known)
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    // The answer to a selection is only certain once its cursor has moved too.
    #[test]
    fn a_cursor_that_comes_after_its_selection_raises_the_question_again() {
        let mut cursor = LateCursor::default();
        let start = Instant::now();
        let after = |micros| Some(start + Duration::from_micros(micros));
        assert!(!cursor.makes_doubtful(after(0), after(10), false));
        assert!(!cursor.makes_doubtful(after(1_000), None, false));
        assert!(cursor.is_awaited());
        assert!(cursor.makes_doubtful(None, after(1_150), false));
        assert!(!cursor.makes_doubtful(None, after(1_200), false));
        // A key pressed much later is another movement.
        assert!(!cursor.makes_doubtful(after(2_000), None, false));
        assert!(!cursor.makes_doubtful(None, after(90_000), false));
        // With a known selection every movement may have ended it.
        assert!(cursor.makes_doubtful(None, after(95_000), true));
        assert!(!cursor.makes_doubtful(after(96_000), after(96_000), true));
    }
}
