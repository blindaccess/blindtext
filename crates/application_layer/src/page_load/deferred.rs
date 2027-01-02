//! The ends of loads that came before the focus was in their page.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use accessible_mirror::navigation_target::LoadPlace;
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

    // Forget what was known of a page, and keep its end if it has ended now. Without room a frame leaves,
    // because the focus of a page that opens goes to the page. What is known of each one may have come
    // after its end, so it is looked at now.
    pub(super) fn note(
        &mut self,
        origin: ReferenceObject<'_>,
        has_ended: bool,
        now: Instant,
        place: &impl Fn(ReferenceObject<'_>) -> LoadPlace,
    ) {
        self.0
            .retain(|load| !load.is_of(origin.sender, origin.path));
        if !has_ended {
            return;
        }
        // A page whose name does not fit is no page that the focus can be in.
        let origin = ObjectAddress::from_reference(origin);
        self.0.extend(origin.map(|origin| DeferredLoad {
            origin,
            observed: now,
        }));
        if self.0.len() > MAXIMUM_DEFERRED_LOADS {
            let places = self.0.iter().map(|load| place(load.origin.as_reference()));
            // the first one of the least place, which is the oldest
            let least = places
                .enumerate()
                .min_by_key(|(index, place)| (*place, *index));
            self.0.remove(least.map_or(0, |(index, _)| index));
        }
    }

    // Drop the ends whose page never had the focus.
    pub(super) fn expire(&mut self, now: Instant) {
        self.0
            .retain(|load| now.duration_since(load.observed) < OPENING_GRACE);
    }

    // Take the end of the page that has the focus. A frame that the user enters later is no page
    // that has just loaded, so the other ends of the application only wait a moment.
    pub(super) fn take(&mut self, sender: &str, path: &str, now: Instant) -> bool {
        let index = self.0.iter().position(|load| load.is_of(sender, path));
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

    // Only these paths are frames.
    fn place(origin: ReferenceObject<'_>) -> LoadPlace {
        if origin.path.starts_with("/frame") {
            LoadPlace::Frame
        } else {
            LoadPlace::Page
        }
    }

    // The window of a browser takes the focus seconds after its page has loaded.
    #[test]
    fn a_page_waits_for_the_window_of_its_browser() {
        let now = Instant::now();
        let later = now + Duration::from_secs(2);
        let mut loads = DeferredLoads::default();
        loads.note(page("/frame"), true, now, &place);
        loads.note(page("/page"), true, now, &place);
        loads.expire(later);
        // another application says nothing about the pages of this one
        assert!(!loads.take(":1.9", "/page", later));
        assert!(loads.take(BROWSER, "/page", later));
        assert!(!loads.take(BROWSER, "/page", later));
        assert!(!loads.take(BROWSER, "/frame", later));
        loads.note(page("/page"), true, now, &place);
        loads.expire(now + OPENING_GRACE);
        assert!(loads.is_empty());
    }

    // A page that loads again has not ended, and the last of many frames do not take its place.
    #[test]
    fn only_the_last_end_of_each_page_waits() {
        let now = Instant::now();
        let mut loads = DeferredLoads::default();
        for has_ended in [true, true, false] {
            loads.note(page("/page"), has_ended, now, &place);
        }
        assert!(loads.is_empty());
        loads.note(page("/page"), true, now, &place);
        for frame in 0..MAXIMUM_DEFERRED_LOADS * 2 {
            loads.note(page(&format!("/frame/{frame}")), true, now, &place);
        }
        assert!(loads.take(BROWSER, "/page", now));
    }

    // The page ended before its frames, and what the mirror knows of it may come later than its end.
    #[test]
    fn the_frames_of_the_mirror_do_not_take_the_place_of_their_page() {
        use accessible_mirror::{
            Mirror, interfaces::Interfaces, navigation_target::load_place,
            test_objects::mirror_with,
        };
        use domain::{Role, StateSet};

        fn add(mirror: &mut Mirror, path: &str, role: Role, parent: &str) {
            let mut object = mirror.edit(BROWSER, path).unwrap();
            object.index_card("", "", 0, Some((BROWSER, parent)));
            object.role(role.number());
            object.states(StateSet::default());
            object.interfaces(Interfaces::default());
        }

        let now = Instant::now();
        for is_page_known in [true, false] {
            let mut mirror = mirror_with(BROWSER, "/window", "", Role::Panel);
            if is_page_known {
                add(&mut mirror, "/page", Role::DocumentWeb, "/window");
            }
            let mut loads = DeferredLoads::default();
            let frames = (0..MAXIMUM_DEFERRED_LOADS).map(|number| format!("/frame/{number}"));
            for path in std::iter::once("/page".to_owned()).chain(frames) {
                if path != "/page" {
                    add(&mut mirror, &path, Role::DocumentWeb, "/page");
                }
                let place = |origin: ReferenceObject<'_>| {
                    let document = mirror.id_of(origin.sender, origin.path);
                    document.map_or(LoadPlace::Unknown, |id| load_place(&mirror, id))
                };
                loads.note(page(&path), true, now, &place);
            }
            add(&mut mirror, "/page", Role::DocumentWeb, "/window");
            assert!(loads.take(BROWSER, "/page", now), "{is_page_known}");
            assert!(!loads.take(BROWSER, "/page", now));
        }
    }
}
