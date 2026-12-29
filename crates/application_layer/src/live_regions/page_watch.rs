//! Which page the user is in, also while nobody can tell it.
//!
//! A page that loads, or an application that is busy, leaves the way from the focus to its page
//! unknown for a while. What the page changes meanwhile waits, because it is told only once.

use std::time::{Duration, Instant};

use domain::{ObjectId, WebPlace};

/// How long the page may be unknown before the last one is taken for it.
const LAST_PAGE_WAIT: Duration = Duration::from_millis(500);
/// How long a change waits if that page is not there either.
const LONGEST_WAIT: Duration = Duration::from_secs(3);

/// Tells whether a change waited too long for its page. It would be read as it is now, and not as it was.
#[must_use]
pub fn is_too_old(arrival: Instant, now: Instant) -> bool {
    now.saturating_duration_since(arrival) >= LONGEST_WAIT
}

/// The page whose changes are told.
#[derive(Debug, Default)]
pub struct PageWatch {
    page: Option<ObjectId>,
    /// Since when nobody can tell the page of the focus, so its changes wait.
    unknown_since: Option<Instant>,
}

impl PageWatch {
    /// The last page that was known.
    #[must_use]
    pub const fn page(&self) -> Option<ObjectId> {
        self.page
    }

    /// Tells whether nobody can tell now the page of the focus.
    #[must_use]
    pub const fn is_unknown(&self) -> bool {
        self.unknown_since.is_some()
    }

    /// Goes to a page, or to none, and tells whether it is another one.
    pub fn enter(&mut self, page: Option<ObjectId>) -> bool {
        std::mem::replace(&mut self.page, page) != page
    }

    /// The page of the focus is known.
    pub const fn find(&mut self) {
        self.unknown_since = None;
    }

    /// The page of the focus is not known. Tells whether it has just been lost.
    pub const fn lose(&mut self, now: Instant) -> bool {
        let is_new = self.unknown_since.is_none();
        if is_new {
            self.unknown_since = Some(now);
        }
        is_new
    }

    /// Leaves the page and what was not known of it.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// The page of the focus, or the last one if nobody can tell it for a while. `is_here` tells whether a
    /// page is still one of this application.
    pub fn presume(
        &mut self,
        place: WebPlace,
        now: Instant,
        is_here: impl Fn(ObjectId) -> bool,
    ) -> WebPlace {
        if place != WebPlace::Unknown {
            self.find();
            return place;
        }
        let since = *self.unknown_since.get_or_insert(now);
        self.page
            .filter(|_| now.saturating_duration_since(since) >= LAST_PAGE_WAIT)
            .filter(|&page| is_here(page))
            .map_or(WebPlace::Unknown, WebPlace::Inside)
    }

    /// When the changes that wait for their page have to be looked at again.
    pub fn next_look(
        &self,
        arrivals: impl Iterator<Item = Instant>,
        now: Instant,
    ) -> Option<Instant> {
        let last_page = self.unknown_since.map(|since| since + LAST_PAGE_WAIT);
        arrivals
            .map(|arrival| arrival + LONGEST_WAIT)
            .chain(last_page)
            .filter(|limit| *limit > now)
            .min()
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    // The way to the page is lost for a moment. After a while the last page is taken for it, if it is there.
    #[test]
    fn a_lost_page_is_taken_for_the_last_one() {
        let page = ObjectId::new(1).unwrap();
        let start = Instant::now();
        let after = |milliseconds| start + Duration::from_millis(milliseconds);
        let mut watch = PageWatch::default();
        assert!(watch.enter(Some(page)) && !watch.enter(Some(page)));
        let unknown = WebPlace::Unknown;
        assert_eq!(watch.presume(unknown, start, |_| true), unknown);
        assert!(watch.is_unknown() && !watch.lose(after(10)));
        assert_eq!(watch.presume(unknown, after(499), |_| true), unknown);
        assert_eq!(watch.presume(unknown, after(500), |_| false), unknown);
        let found = WebPlace::Inside(page);
        assert_eq!(watch.presume(unknown, after(500), |one| one == page), found);
        // once it is known, the wait begins again
        assert_eq!(watch.presume(found, after(600), |_| true), found);
        assert!(!watch.is_unknown());
        assert_eq!(watch.presume(unknown, after(700), |_| true), unknown);
        watch.clear();
        assert_eq!((watch.page(), watch.is_unknown()), (None, false));
    }

    // The reader wakes up to take the last page, and later to leave each change that waited in vain.
    #[test]
    fn what_waits_for_its_page_is_looked_at_in_time() {
        let start = Instant::now();
        let after = |milliseconds| start + Duration::from_millis(milliseconds);
        let mut watch = PageWatch::default();
        assert!(watch.lose(start));
        let changes = [after(100), after(20)];
        let look = |now| watch.next_look(changes.into_iter(), now);
        assert_eq!(look(after(200)), Some(after(500)));
        assert_eq!(look(after(500)), Some(after(3_020)));
        assert_eq!(look(after(3_020)), Some(after(3_100)));
        assert_eq!(look(after(3_100)), None);
        assert!(is_too_old(after(20), after(3_020)) && !is_too_old(after(100), after(3_020)));
    }
}
