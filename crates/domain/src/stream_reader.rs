//! Order of the objects of a continuous reading (`f17.055` and `f17.056`).
//!
//! It follows `StreamToward` and `StreamFrom` without memory from the heap and without a
//! direct access to the mirror.

use crate::Relation;

/// Direction in which the reading flow chain is walked (`f17.055` and `f17.056`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirectionStream {
    /// Moves forward to the next object through `Relacion::FlujoHacia` (`f17.055`).
    Forward,
    /// Moves back to the previous object through `Relacion::FlujoDesde` (`f17.056`).
    Back,
}

impl DirectionStream {
    /// Returns the at-spi relation matching the walk direction.
    #[must_use]
    pub const fn relation(self) -> Relation {
        match self {
            Self::Forward => Relation::StreamToward,
            Self::Back => Relation::StreamFrom,
        }
    }
}

/// Objects of a reading whose links arrive one at a time. Its length has no limit.
pub struct TraversalStream<I, const N: usize> {
    starting: I,
    current_item: I,
    recent: [Option<I>; N],
    oldest: usize,
    /// An object left behind to find a circle of any length: the next one is left twice as far.
    checkpoint: I,
    until_next: u32,
    distance: u32,
}

impl<I: Copy + Eq, const N: usize> TraversalStream<I, N> {
    /// Start at an object.
    #[must_use]
    pub const fn new_item(starting: I) -> Self {
        Self {
            starting,
            current_item: starting,
            recent: [None; N],
            oldest: 0,
            checkpoint: starting,
            until_next: 1,
            distance: 1,
        }
    }

    /// Return the object where the reading goes on.
    #[must_use]
    pub const fn current_item(&self) -> &I {
        &self.current_item
    }

    /// Go on to another object, unless the reading started there or has just been there.
    pub fn approve(&mut self, following: I) -> bool {
        if following == self.starting
            || following == self.checkpoint
            || self.recent.contains(&Some(following))
        {
            return false;
        }
        self.until_next -= 1;
        if self.until_next == 0 {
            self.checkpoint = following;
            self.distance = self.distance.saturating_mul(2);
            self.until_next = self.distance;
        }
        if let Some(space) = self.recent.get_mut(self.oldest) {
            *space = Some(following);
        }
        self.oldest = (self.oldest + 1) % N.max(1);
        self.current_item = following;
        true
    }
}

#[cfg(test)]
mod test_suite {
    use super::TraversalStream;

    // Follow a chain until it ends or repeats an object, and count its objects.
    fn traverse(next: impl Fn(u32) -> Option<u32>) -> (u32, bool) {
        let mut reading = TraversalStream::<u32, 4>::new_item(1);
        for count in 1..=5_000 {
            let Some(following) = next(*reading.current_item()) else {
                return (count, false);
            };
            if !reading.approve(following) {
                return (count, true);
            }
        }
        (u32::MAX, false)
    }

    // A document may have any number of paragraphs.
    #[test]
    fn a_long_document_is_read_to_its_end() {
        assert_eq!(
            traverse(|item| (item < 3_000).then_some(item + 1)),
            (3_000, false)
        );
        assert_eq!(traverse(|_| None), (1, false));
    }

    // A circle through the start is found at any length, and a short one anywhere.
    #[test]
    fn a_circle_stops_the_reading() {
        assert_eq!(traverse(Some), (1, true));
        assert_eq!(traverse(|item| Some(item % 3 + 1)), (3, true));
        assert_eq!(traverse(|item| Some(item % 40 + 1)), (40, true));
        assert_eq!(
            traverse(|item| Some(if item == 9 { 6 } else { item + 1 })),
            (9, true)
        );
        // a long circle after an introduction is read again, but not for ever
        let (count, is_circle) = traverse(|item| Some(if item == 18 { 2 } else { item + 1 }));
        assert!(is_circle && count < 18 * 4, "{count}");
    }
}
