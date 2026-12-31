//! The ends of loads that came before the focus was in their page.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use domain::{ObjectAddress, ReferenceObject};

/// A page ends its load together with all its frames.
const MAXIMUM_DEFERRED_LOADS: usize = 32;
/// How long an end waits while the focus is in another page of the same application.
const FOCUS_GRACE: Duration = Duration::from_secs(1);
/// How long an end waits while the focus is in no page of its application. A browser that opens
/// gives the focus to its page some seconds after the end of the load.
const OPENING_GRACE: Duration = Duration::from_secs(5);

/// The end of a load, with the page that told it.
#[derive(Debug)]
struct DeferredLoad {
    origin: ObjectAddress,
    observed: Instant,
    /// It is known to be a part of another page.
    is_frame: bool,
}

impl DeferredLoad {
    fn is_of(&self, sender: &str, path: &str) -> bool {
        self.origin.as_reference() == ReferenceObject { sender, path }
    }
}

/// The last end of each page, in order.
#[derive(Debug, Default)]
pub(super) struct DeferredLoads(VecDeque<DeferredLoad>);

impl DeferredLoads {
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    // Forget what was known of a page, and keep its end if it has ended now. Without room the oldest
    // frame leaves its place, because the focus of a page that opens goes to the page.
    pub(super) fn note(
        &mut self,
        origin: ReferenceObject<'_>,
        (has_ended, is_frame): (bool, bool),
        now: Instant,
    ) {
        self.0
            .retain(|load| !load.is_of(origin.sender, origin.path));
        if !has_ended {
            return;
        }
        if self.0.len() == MAXIMUM_DEFERRED_LOADS {
            let frame = self.0.iter().position(|load| load.is_frame);
            self.0.remove(frame.unwrap_or_default());
        }
        // A page whose name does not fit is no page that the focus can be in.
        let origin = ObjectAddress::from_reference(origin);
        self.0.extend(origin.map(|origin| DeferredLoad {
            origin,
            observed: now,
            is_frame,
        }));
    }

    // Drop the ends whose page never had the focus.
    pub(super) fn expire(&mut self, now: Instant) {
        self.0
            .retain(|load| now.duration_since(load.observed) < OPENING_GRACE);
    }

    // Take the end of the page that has the focus. A frame that the user enters later is no page
    // that has just loaded, so the other ends of the application only wait a moment.
    pub(super) fn take(&mut self, sender: &str, file_path: &str, now: Instant) -> bool {
        let index = self.0.iter().position(|load| load.is_of(sender, file_path));
        let taken = index.and_then(|index| self.0.remove(index));
        self.0.retain(|load| {
            load.origin.as_reference().sender != sender
                || now.duration_since(load.observed) < FOCUS_GRACE
        });
        taken.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BROWSER: &str = ":1.5";

    fn page(path: &str) -> ReferenceObject<'_> {
        ReferenceObject {
            sender: BROWSER,
            path,
        }
    }

    // The window of a browser takes the focus seconds after its page has loaded.
    #[test]
    fn a_page_waits_for_the_window_of_its_browser() {
        let now = Instant::now();
        let later = now + Duration::from_secs(2);
        let mut loads = DeferredLoads::default();
        loads.note(page("/frame"), (true, true), now);
        loads.note(page("/page"), (true, false), now);
        loads.expire(later);
        // another application says nothing about the pages of this one
        assert!(!loads.take(":1.9", "/page", later));
        assert!(loads.take(BROWSER, "/page", later));
        assert!(!loads.take(BROWSER, "/page", later));
        assert!(!loads.take(BROWSER, "/frame", later));
        loads.note(page("/page"), (true, false), now);
        loads.expire(now + OPENING_GRACE);
        assert!(loads.is_empty());
    }

    // A page that loads again has not ended, and the last of many frames do not take its place.
    #[test]
    fn only_the_last_end_of_each_page_waits() {
        let now = Instant::now();
        let mut loads = DeferredLoads::default();
        for has_ended in [true, true, false] {
            loads.note(page("/page"), (has_ended, false), now);
        }
        assert!(loads.is_empty());
        loads.note(page("/page"), (true, false), now);
        for frame in 0..MAXIMUM_DEFERRED_LOADS * 2 {
            loads.note(page(&format!("/frame/{frame}")), (true, true), now);
        }
        assert!(loads.take(BROWSER, "/page", now));
    }
}
