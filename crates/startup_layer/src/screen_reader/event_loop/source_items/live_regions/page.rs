//! Follows the page of the focus, also while nobody can tell which one it is.
//!
//! A page that loads, or an application that is busy, leaves the way from the focus to its page
//! unknown for a while. What the page changes meanwhile waits here, because it is told only once.

use std::time::{Duration, Instant};

use domain::ObjectId;
use infrastructure_atspi::mirror::Mirror;
use infrastructure_atspi::navigation_target::{
    Privacy, WebPlace, privacy_of, web_document, web_place,
};
use infrastructure_atspi::service::ServiceMirror;

use super::super::super::ReaderLoop;
use super::LiveRegions;
use super::pending::PendingRegion;
use super::source::allows_text;
use super::turns::follow_page;

/// How long the page may be unknown before the last one is taken for it.
const LAST_PAGE_WAIT: Duration = Duration::from_millis(500);
/// How long a change waits if that page is not there either.
const LONGEST_WAIT: Duration = Duration::from_secs(3);

impl LiveRegions {
    // When the changes that wait for their page have to be looked at again.
    pub(super) fn page_deadline(&self, now: Instant) -> Option<Instant> {
        let last_page = self.unknown_since.map(|since| since + LAST_PAGE_WAIT);
        let busy = self.pending.iter().filter(|slot| slot.busy());
        busy.map(|slot| slot.arrival + LONGEST_WAIT)
            .chain(last_page)
            .filter(|limit| *limit > now)
            .min()
    }

    // Go on with the changes that waited to know that this is their page.
    fn adopt(&mut self, service: &mut ServiceMirror, document: ObjectId) {
        let mut found = false;
        for slot in &mut self.pending {
            found |= slot.enter_page(service, document);
        }
        if found {
            follow_page(
                &mut self.pending,
                self.arrived,
                (service.mirror(), document),
            );
        }
    }

    // Leave the changes that nobody needs any more while the page is not known.
    fn leave(&mut self, service: &mut ServiceMirror, is_old: impl Fn(&PendingRegion) -> bool) {
        for slot in &mut self.pending {
            if slot.busy() && is_old(slot) {
                slot.discard(service);
            }
        }
    }

    // The last page, if it is still one of this application.
    fn last_page(&self, mirror: &Mirror, bus: &str) -> Option<ObjectId> {
        let page = self.document?;
        let is_here = mirror
            .reference(page)
            .is_some_and(|(sender, _)| sender == bus);
        (is_here && web_document(mirror, page) == Some(page)).then_some(page)
    }

    // The page of the focus, or the last one if nobody can tell it for a while.
    fn presumed(
        &mut self,
        mirror: &Mirror,
        (place, bus): (WebPlace, &str),
        now: Instant,
    ) -> WebPlace {
        if place != WebPlace::Unknown {
            self.unknown_since = None;
            return place;
        }
        let since = *self.unknown_since.get_or_insert(now);
        let last = self.last_page(mirror, bus);
        last.filter(|_| now.saturating_duration_since(since) >= LAST_PAGE_WAIT)
            .map_or(WebPlace::Unknown, WebPlace::Inside)
    }

    // Follow the page of the focus, and tell whether its changes can be said now.
    fn follow(
        &mut self,
        service: &mut ServiceMirror,
        place: (WebPlace, &str),
        now: Instant,
    ) -> bool {
        match self.presumed(service.mirror(), place, now) {
            WebPlace::Inside(document) => {
                // What waited too long would be read as it is now, and not as it was.
                let is_old = |slot: &PendingRegion| {
                    slot.waits_for_page() && now - slot.arrival >= LONGEST_WAIT
                };
                self.leave(service, is_old);
                self.select(service, Some(document));
                self.adopt(service, document);
                true
            }
            WebPlace::Outside => {
                self.leave(service, PendingRegion::waits_for_page);
                self.select(service, None);
                false
            }
            WebPlace::Unknown => {
                let is_old = |slot: &PendingRegion| now - slot.arrival >= LONGEST_WAIT;
                self.leave(service, is_old);
                false
            }
        }
    }
}

impl ReaderLoop {
    // Tell where the focus is. A window that the user has left has no page.
    pub(in super::super) fn page_of_focus(&self) -> WebPlace {
        if self.bus.is_empty() || self.window_of_focus_disabled() {
            return WebPlace::Outside;
        }
        let mirror = self.live.service_ref().mirror();
        mirror
            .id_de(self.bus.as_str(), self.file_path.as_str())
            .map_or(WebPlace::Unknown, |focus| web_place(mirror, focus))
    }

    // Follow the page of the focus, and tell whether its changes can be said now.
    pub(super) fn follow_live_page(&mut self, now: Instant) -> bool {
        let place = self.page_of_focus();
        let regions = &mut self.announcement.live_regions;
        regions.follow(self.live.service(), (place, self.bus.as_str()), now)
    }

    // Ask again for the way from the focus to its page, once for each time that it is lost.
    pub(super) fn look_for_the_page(&mut self) {
        let since = &mut self.announcement.live_regions.unknown_since;
        let is_new = since.is_none();
        since.get_or_insert_with(Instant::now);
        if is_new && !self.focus_is_being_asked() {
            self.note_unanswered_focus(true);
        }
    }
}

// Tell whether what an object said can still be heard. A page may take a message away at once,
// but its object may also have gone to another page or have become something else.
pub(super) fn is_still_public(mirror: &Mirror, document: ObjectId, source: ObjectId) -> bool {
    mirror.accessible_object(source).is_none_or(|view| {
        let is_here = || match web_place(mirror, source) {
            WebPlace::Inside(page) => page == document,
            WebPlace::Outside | WebPlace::Unknown => true,
        };
        let is_public = || allows_text(view) && privacy_of(mirror, source) != Privacy::Private;
        view.defunct() || is_public() && is_here()
    })
}

#[cfg(test)]
mod tests {
    use super::super::super::super::test_events::{declare_old, web_page};
    use super::*;

    const SENDER: &str = ":1.7";

    // The card of the button is on its way, or its place in the page is in doubt.
    #[test]
    fn a_way_that_is_not_known_is_not_a_way_out() {
        let mut mirror = web_page(SENDER, "/page", &["/button", "/text"]);
        let id = |mirror: &Mirror, path| mirror.id_de(SENDER, path).unwrap();
        let page = id(&mirror, "/page");
        assert_eq!(
            web_place(&mirror, id(&mirror, "/button")),
            WebPlace::Inside(page)
        );
        declare_old(&mut mirror, SENDER, "/button", "accessible-parent");
        assert_eq!(
            web_place(&mirror, id(&mirror, "/button")),
            WebPlace::Unknown
        );
        assert_eq!(
            web_place(&mirror, id(&mirror, "/text")),
            WebPlace::Inside(page)
        );
    }

    // A message is not said any more when its object may be a password.
    #[test]
    fn a_message_whose_object_changed_is_not_said() {
        let mut mirror = web_page(SENDER, "/page", &["/text", "/other"]);
        let id = |mirror: &Mirror, path| mirror.id_de(SENDER, path).unwrap();
        let page = id(&mirror, "/page");
        assert!(is_still_public(&mirror, page, id(&mirror, "/text")));
        assert!(!is_still_public(
            &mirror,
            id(&mirror, "/other"),
            id(&mirror, "/text")
        ));
        declare_old(&mut mirror, SENDER, "/text", "accessible-role");
        assert!(!is_still_public(&mirror, page, id(&mirror, "/text")));
    }
}
