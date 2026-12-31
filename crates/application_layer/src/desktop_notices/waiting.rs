//! The notices that nobody has asked about yet.

use std::collections::VecDeque;

use domain::{ObjectAddress, ReferenceObject};

use crate::queries::EVENTS_PER_BATCH;

/// Notices that wait for a question. All the ones of a batch fit.
const CAPACITY: usize = EVENTS_PER_BATCH;

/// The notices that wait to be asked. The ones that are surely notices go before the objects of the
/// desktop that nobody knows yet, and take their place if there is no other.
#[derive(Debug)]
pub struct WaitingNotices<K> {
    notices: VecDeque<WaitingNotice<K>>,
    /// How many notices have come, which gives each one its turn.
    seen: u64,
}

/// A notice, with the kind that its question needs.
#[derive(Clone, Copy, Debug)]
pub struct WaitingNotice<K> {
    pub source: ObjectAddress,
    pub kind: K,
    /// It is surely a notice, and not one more object of the desktop.
    pub is_sure: bool,
    /// Its place among all the ones that came.
    pub turn: u64,
}

impl<K> Default for WaitingNotices<K> {
    // The memory is reserved once, at the start.
    fn default() -> Self {
        Self {
            notices: VecDeque::with_capacity(CAPACITY),
            seen: 0,
        }
    }
}

impl<K> WaitingNotices<K> {
    /// Tells whether an object is already here.
    #[must_use]
    pub fn has(&self, source: ReferenceObject<'_>) -> bool {
        self.notices
            .iter()
            .any(|waiting| waiting.source.as_reference() == source)
    }

    /// Takes the first one whose application can be asked. A busy one does not hold the others.
    pub fn take(&mut self, mut has_room: impl FnMut(&str) -> bool) -> Option<WaitingNotice<K>> {
        let mut waiting = self.notices.iter();
        let place = waiting.position(|notice| has_room(notice.source.as_reference().sender))?;
        self.notices.remove(place)
    }

    /// Leaves all of them, and goes on counting the turns.
    pub fn clear(&mut self) {
        self.notices.clear();
    }

    /// Keeps a notice that has just come. Tells whether nothing was lost.
    pub fn keep(&mut self, source: ObjectAddress, kind: K, is_sure: bool) -> bool {
        self.seen += 1;
        let notice = WaitingNotice {
            source,
            kind,
            is_sure,
            turn: self.seen,
        };
        let is_full = self.notices.len() == CAPACITY;
        let sure = self
            .notices
            .iter()
            .take_while(|waiting| waiting.is_sure)
            .count();
        if is_full && (!notice.is_sure || sure == self.notices.len()) {
            return false;
        }
        if is_full {
            self.notices.pop_back();
        }
        let place = if notice.is_sure {
            sure
        } else {
            self.notices.len()
        };
        self.notices.insert(place, notice);
        !is_full
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    fn object(sender: &str, path: &str) -> ObjectAddress {
        ObjectAddress::from_reference(ReferenceObject { sender, path }).unwrap()
    }

    fn keep(notices: &mut WaitingNotices<()>, path: &str, is_sure: bool) -> bool {
        notices.keep(object(":1.1", path), (), is_sure)
    }

    // The first notice waits for its busy application, and the one after it does not wait for it.
    #[test]
    fn a_busy_application_does_not_hold_the_others() {
        let mut notices = WaitingNotices::default();
        assert!(notices.keep(object(":1.9", "/busy"), (), true));
        assert!(keep(&mut notices, "/free", true));
        let taken = notices.take(|bus| bus != ":1.9").unwrap();
        assert_eq!(taken.source.as_reference().path, "/free");
        assert!(notices.take(|bus| bus != ":1.9").is_none());
        // it keeps the turn in which it came
        assert_eq!((taken.turn, notices.take(|_| true).unwrap().turn), (2, 1));
    }

    // Every event of a batch may be a notice, and none of them is lost.
    #[test]
    fn a_whole_batch_of_notices_waits() {
        let mut notices = WaitingNotices::default();
        for index in 0..EVENTS_PER_BATCH {
            assert!(keep(&mut notices, &format!("/{index}"), true));
        }
    }

    // A desktop shows many unknown objects at once, and the only real notice comes the last.
    #[test]
    fn a_sure_notice_always_has_a_place() {
        let mut notices = WaitingNotices::default();
        for index in 0..CAPACITY {
            assert!(keep(&mut notices, &format!("/{index}"), false));
        }
        assert!(!keep(&mut notices, "/unknown", false));
        for path in ["/first", "/second"] {
            assert!(!keep(&mut notices, path, true));
        }
        let paths: Vec<_> = notices
            .notices
            .iter()
            .map(|notice| notice.source.as_reference().path)
            .collect();
        assert_eq!(paths[..3], ["/first", "/second", "/0"]);
        assert_eq!(paths.len(), CAPACITY);
        // among sure ones the first that came stay
        for index in 0..CAPACITY {
            keep(&mut notices, &format!("/sure{index}"), true);
        }
        assert!(notices.notices.iter().all(|notice| notice.is_sure));
        assert!(notices.has(object(":1.1", "/first").as_reference()));
        notices.clear();
        assert!(notices.take(|_| true).is_none());
    }
}
