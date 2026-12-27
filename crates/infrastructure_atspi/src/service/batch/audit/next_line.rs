//! Where the line that follows another one begins.

use domain::RangeText;

use super::protocol::Container;
use super::{RequestReview, ReviewScope, StateReview, Step};

impl RequestReview {
    // The next line begins right where this one ends, unless there is a line break in between.
    pub(super) fn next_offset(&self, end_point: usize) -> Option<i32> {
        let end_point = i32::try_from(end_point).ok()?;
        (end_point < self.sequence_length).then_some(end_point)
    }

    // Go past the line break when the same line comes again for the place where it ends.
    pub(super) fn skips_line_break(
        &mut self,
        view: Container,
        from: i32,
        range: Option<RangeText>,
    ) -> bool {
        let previous = self.fragments.last().map(|piece| piece.range_extent);
        let repeats = range.is_some() && range == previous;
        if !repeats || self.chromium || self.scope == ReviewScope::Document {
            return false;
        }
        match usize::try_from(from) {
            Ok(end) if previous.is_some_and(|line| line.end_point() == end) => {
                match next_displacement(end, self.sequence_length) {
                    Some(following) => self.step = Step::Line(view, following),
                    None => self.complete(StateReview::CompleteState),
                }
                true
            }
            _ => false,
        }
    }
}

pub(super) fn next_displacement(end_point: usize, sequence_length: i32) -> Option<i32> {
    let following = i32::try_from(end_point).ok()?.checked_add(1)?;
    (following <= sequence_length).then_some(following)
}
