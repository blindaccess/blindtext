//! Follows the page of the focus, also while nobody can tell which one it is.
//!
//! A page that loads, or an application that is busy, leaves the way from the focus to its page
//! unknown for a while. What the page changes meanwhile waits here, because it is told only once.

use std::time::Instant;

use crate::applications::Service;
use accessible_mirror::{
    Mirror,
    navigation_target::{Privacy, privacy_of, web_document, web_place},
};
use application_layer::live_regions::is_too_old;
use domain::{ObjectId, WebPlace};

use super::super::super::ReaderLoop;
use super::LiveRegions;
use super::pending::PendingRegion;
use super::source::allows_text;
use super::turns::follow_page;

impl LiveRegions {
    // Go on with the changes that waited to know that this is their page.
    fn adopt(&mut self, service: &mut Service, document: ObjectId) {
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
    fn leave(&mut self, service: &mut Service, is_old: impl Fn(&PendingRegion) -> bool) {
        for slot in &mut self.pending {
            if slot.busy() && is_old(slot) {
                slot.discard(service);
            }
        }
    }

    // Follow the page of the focus, and tell whether its changes can be said now.
    fn follow(
        &mut self,
        service: &mut Service,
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
        if self.bus.is_empty() || self.window_of_focus_disabled() {
            return WebPlace::Outside;
        }
        let mirror = self.live.service_ref().mirror();
        mirror
            .id_of(self.bus.as_str(), self.file_path.as_str())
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
        let page = &mut self.announcement.live_regions.page;
        if page.lose(Instant::now()) && !self.focus_is_being_asked() {
            self.note_unanswered_focus(true);
        }
    }
}

// Tell whether an object is a page of this application.
fn is_page_of(mirror: &Mirror, bus: &str, page: ObjectId) -> bool {
    let reference = mirror.reference(page);
    reference.is_some_and(|(sender, _)| sender == bus) && web_document(mirror, page) == Some(page)
}

// Tell whether what an object said can still be heard. A page may take a message away at once,
// but its object may also have gone to another page or have become something else.
pub(super) fn is_still_public(mirror: &Mirror, document: ObjectId, source: ObjectId) -> bool {
    mirror.accessible_object(source).is_none_or(|view| {
        let is_here = || match web_place(mirror, source) {
            WebPlace::Inside(page) => page == document,
            WebPlace::Outside | WebPlace::Unknown => true,
        };
        let is_public = || allows_text(view) && privacy_of(mirror, source) == Privacy::Public;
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
                container.role(domain::Role::Panel.input_value());
                container.states(domain::StateSet::default());
                container.interfaces(accessible_mirror::interfaces::Interfaces::default());
                parent = path;
            }
            let page = mirror.id_of(SENDER, "/page").unwrap();
            let deepest = mirror.id_of(SENDER, &parent).unwrap();
            assert_eq!(web_place(&mirror, deepest), WebPlace::Inside(page));
        }
    }

    // A message is not said any more when its object may be a password.
    #[test]
    fn a_message_whose_object_changed_is_not_said() {
        let mut mirror = web_page(SENDER, "/page", &["/text", "/other"]);
        let id = |mirror: &Mirror, path| mirror.id_of(SENDER, path).unwrap();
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
