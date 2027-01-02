//! Where the line that follows another one begins.

use domain::RangeText;

use super::protocol::Container;
use super::{RequestReview, Step};
use application_layer::queries::StateReview;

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
        let last = self.fragments.last().map(|piece| piece.range_extent);
        // a line that was read by parts comes again whole
        let previous = self.divided_line.or(last);
        let repeats = range.is_some() && range == previous;
        if !repeats || self.chromium {
            return false;
        }
        match usize::try_from(from) {
            Ok(end) if previous.is_some_and(|line| line.end() == end) => {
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
    // past the last line break there is nothing to ask
    (following < sequence_length).then_some(following)
}
