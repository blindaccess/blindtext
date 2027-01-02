//! Follows the page of the focus, also while nobody can tell which one it is.
//!
//! A page that loads, or an application that is busy, leaves the way from the focus to its page
//! unknown for a while. What the page changes meanwhile waits here, because it is told only once.

use std::time::Instant;

use crate::applications::AppQueries;
use accessible_mirror::navigation_target::web_place;
use application_layer::live_regions::{is_too_old, permissions::is_page_of};
use domain::{ObjectId, WebPlace};

use super::super::super::ReaderLoop;
use super::LiveRegions;
use super::pending::PendingRegion;
use super::turns::follow_page;

impl LiveRegions {
    // Go on with the changes that waited to know that this is their page.
    fn adopt(&mut self, service: &mut AppQueries, document: ObjectId) {
        let mut found = false;
        for slot in &mut self.pending {
            found |= slot.enter_page(service, document);
        }
        if found {
            follow_page(
                &mut self.pending,
                self.arrivals.last_place(),
                (service.mirror(), document),
            );
        }
    }

    // Leave the changes that nobody needs any more while the page is not known.
    fn leave(&mut self, service: &mut AppQueries, is_old: impl Fn(&PendingRegion) -> bool) {
        for slot in &mut self.pending {
            if slot.busy() && is_old(slot) {
                slot.discard(service);
            }
        }
    }

    // Follow the page of the focus, and tell whether its changes can be said now.
    fn follow(
        &mut self,
        service: &mut AppQueries,
        (place, bus): (WebPlace, &str),
        now: Instant,
    ) -> bool {
        let mirror = service.mirror();
        let is_here = |page| is_page_of(mirror, bus, page);
        match self.page.presume(place, now, is_here) {
            WebPlace::Inside(document) => {
                // What waited too long would be read as it is now, and not as it was.
                let is_old =
                    |slot: &PendingRegion| slot.waits_for_page() && is_too_old(slot.arrival, now);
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
                let is_old = |slot: &PendingRegion| is_too_old(slot.arrival, now);
                self.leave(service, is_old);
                false
            }
        }
    }
}

impl ReaderLoop {
    // Tell where the focus is. A window that the user has left has no page.
    pub(in super::super) fn page_of_focus(&self) -> WebPlace {
        if self.desk.bus.is_empty() || self.window_of_focus_disabled() {
            return WebPlace::Outside;
        }
        let mirror = self.desk.live.service_ref().mirror();
        mirror
            .id_of(self.desk.bus.as_str(), self.desk.path.as_str())
            .map_or(WebPlace::Unknown, |focus| web_place(mirror, focus))
    }

    // Follow the page of the focus, and tell whether its changes can be said now.
    pub(super) fn follow_live_page(&mut self, now: Instant) -> bool {
        let place = self.page_of_focus();
        let regions = &mut self.announcement.live_regions;
        regions.follow(
            self.desk.live.service(),
            (place, self.desk.bus.as_str()),
            now,
        )
    }

    // Ask again for the way from the focus to its page, once for each time that it is lost.
    pub(super) fn look_for_the_page(&mut self) {
        let page = &mut self.announcement.live_regions.page;
        if page.lose(Instant::now()) && !self.focus_is_being_asked() {
            self.note_unanswered_focus(true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use accessible_mirror::Mirror;
    use accessible_mirror::test_objects::{declare_old, web_page};

    const SENDER: &str = ":1.7";

    // The card of the button is on its way, or its place in the page is in doubt.
    #[test]
    fn a_way_that_is_not_known_is_not_a_way_out() {
        let mut mirror = web_page(SENDER, "/page", &["/button", "/text"]);
        let id = |mirror: &Mirror, path| mirror.id_of(SENDER, path).unwrap();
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

    // A page may nest more containers than the ones that are asked for a focus.
    #[test]
    fn a_deep_button_is_still_in_its_page() {
        for levels in [46, 47, 48, 90] {
            let mut mirror = web_page(SENDER, "/page", &[]);
            let mut parent = "/page".to_owned();
            for level in 0..levels {
                let path = format!("/level/{level}");
                let mut container = mirror.edit(SENDER, &path).unwrap();
                container.index_card("", "", 0, Some((SENDER, &parent)));
                container.role(domain::Role::Panel.number());
                container.states(domain::StateSet::default());
                container.interfaces(accessible_mirror::interfaces::Interfaces::default());
                parent = path;
            }
            let page = mirror.id_of(SENDER, "/page").unwrap();
            let deepest = mirror.id_of(SENDER, &parent).unwrap();
            assert_eq!(web_place(&mirror, deepest), WebPlace::Inside(page));
        }
    }
}
