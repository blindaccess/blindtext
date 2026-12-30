//! Coalesce redundant review invalidations after applying every event to the mirror.

use std::time::{Duration, Instant};

use domain::{AccessibleEvent, ChangeText, Happening, ObjectProperty, ReferenceObject};

use crate::queries::EVENTS_PER_BATCH;

const REVIEW_INTERVAL: Duration = Duration::from_millis(8);

// Keep source invalidation separate from rebuilding the document order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReviewChange {
    Content,
    Structure,
}

/// The changes of the current batch, whose references are only borrowed until it ends.
#[derive(Debug)]
pub struct ReviewChanges<'a> {
    entries: [Option<(ReferenceObject<'a>, ReviewChange, Instant)>; EVENTS_PER_BATCH],
}

impl Default for ReviewChanges<'_> {
    // Never defer work to a later batch.
    fn default() -> Self {
        Self {
            entries: [None; EVENTS_PER_BATCH],
        }
    }
}

impl<'a> ReviewChanges<'a> {
    /// Tells whether an event still has to invalidate the review. The ones that do not change it, always.
    pub fn accepts(&mut self, event: &AccessibleEvent<'a>, time: Instant) -> bool {
        let change = match event.what {
            Happening::Text {
                change: ChangeText::Insertion,
                ..
            }
            | Happening::Property(ObjectProperty::Name, _) => ReviewChange::Content,
            Happening::Child(..)
            | Happening::Property(ObjectProperty::Role | ObjectProperty::Parent, _) => {
                ReviewChange::Structure
            }
            _ => return true,
        };
        self.record_change(event.source, change, time)
    }

    // Priority ordering can put a newer event before an older one.
    fn record_change(
        &mut self,
        reference: ReferenceObject<'a>,
        change: ReviewChange,
        time: Instant,
    ) -> bool {
        for slot in &mut self.entries {
            let Some((object, kind, observed)) = slot else {
                *slot = Some((reference, change, time));
                return true;
            };
            if *object == reference && *kind == change {
                if time.max(*observed).duration_since(time.min(*observed)) < REVIEW_INTERVAL {
                    return false;
                }
                *observed = time;
                return true;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A burst must not extend its own deadline or hide a different object.
    #[test]
    fn review_burst_keeps_distinct_changes() {
        let mut changes = ReviewChanges::default();
        let start = Instant::now();
        let object = ReferenceObject {
            sender: ":1.4",
            path: "/first",
        };
        let other = ReferenceObject {
            path: "/second",
            ..object
        };
        let inside = start + Duration::from_millis(7);
        assert!(changes.record_change(object, ReviewChange::Content, start));
        assert!(changes.record_change(other, ReviewChange::Content, inside));
        assert!(!changes.record_change(object, ReviewChange::Content, inside));
        assert!(changes.record_change(object, ReviewChange::Structure, inside));
        assert!(!changes.record_change(object, ReviewChange::Structure, start));
        assert!(changes.record_change(object, ReviewChange::Content, start + REVIEW_INTERVAL));
    }
}
