//! Coalesce redundant review invalidations after applying every event to the mirror.

use std::time::{Duration, Instant};

use infrastructure_atspi::batch_events::SLOTS_BATCH;
use infrastructure_atspi::input_event::{AtspiEvent, ReferenceObject};

const REVIEW_INTERVAL: Duration = Duration::from_millis(8);

// Keep source invalidation separate from rebuilding the document order.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ReviewChange {
    Content,
    Structure,
}

// Retain borrowed references only until the current batch ends.
pub(super) struct ReviewChanges<'a> {
    entries: [Option<(ReferenceObject<'a>, ReviewChange, Instant)>; SLOTS_BATCH],
}

impl Default for ReviewChanges<'_> {
    // Never defer work to a later batch.
    fn default() -> Self {
        Self {
            entries: [None; SLOTS_BATCH],
        }
    }
}

impl<'a> ReviewChanges<'a> {
    // Leave focus, announcements and unrelated events untouched.
    pub(super) fn accepts(&mut self, event: &AtspiEvent<'a>, time: Instant) -> bool {
        let change = match (event.class_kind, event.value_type, event.detail) {
            ("Object", "TextChanged", "insert")
            | ("Object", "PropertyChange", "accessible-name") => ReviewChange::Content,
            ("Object", "ChildrenChanged", _)
            | ("Object", "PropertyChange", "accessible-role" | "accessible-parent") => {
                ReviewChange::Structure
            }
            _ => return true,
        };
        self.record_change(event.accessible_object, change, time)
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
            file_path: "/first",
        };
        let other = ReferenceObject {
            file_path: "/second",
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
