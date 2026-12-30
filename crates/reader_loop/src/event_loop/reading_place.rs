//! Where something was being read, to know whether the focus has gone to another place.

use accessible_mirror::{
    Mirror,
    navigation_target::{HEIGHT_MAXIMUM, enclosing_window, find_document},
};
use application_layer::waiting_speech::Scope;
use domain::{ObjectId, Role};

use super::ReaderLoop;

/// The web page and the window of an object, when they are known.
#[derive(Clone, Copy, Default)]
pub(super) struct ReadingPlace {
    page: Option<ObjectId>,
    window: Option<ObjectId>,
}

impl ReadingPlace {
    pub(super) fn of(mirror: &Mirror, object: ObjectId) -> Self {
        Self {
            page: page_of(mirror, object),
            window: enclosing_window(mirror, object),
        }
    }

    // The place of a text that is read aloud, which goes through the pages inside its page.
    pub(super) fn of_text(mirror: &Mirror, object: ObjectId) -> Self {
        let mut place = Self::of(mirror, object);
        let above = |page| mirror.accessible_object(page)?.as_domain().parent_node;
        for _ in 0..HEIGHT_MAXIMUM {
            let outer = place.page.and_then(above);
            let Some(page) = outer.and_then(|outer| page_of(mirror, outer)) else {
                return place;
            };
            place.page = Some(page);
        }
        // Pages that go around in circles have no outer one.
        place.page = None;
        place
    }

    // Tell whether both are known to be in different pages or, if one has no page, windows.
    pub(super) fn differs(self, other: Self) -> bool {
        let pages = self.page.zip(other.page);
        let places = pages.or_else(|| self.window.zip(other.window));
        places.is_some_and(|(own, other)| own != other)
    }
}

/// The application of the focus, by the mark of its name in the bus, and where the focus is in it.
#[derive(Clone, Copy, Default)]
pub(super) struct FocusSite {
    application: Option<Scope>,
    place: ReadingPlace,
}

impl FocusSite {
    fn new(sender: &str, place: ReadingPlace) -> Self {
        Self {
            application: Some(Scope::of_application(sender)),
            place,
        }
    }

    // Tell whether both are known to be different ones.
    pub(super) fn is_another(self, other: &Self) -> bool {
        let applications = self.application.zip(other.application);
        applications.is_some_and(|(own, other)| own != other) || self.place.differs(other.place)
    }
}

impl ReaderLoop {
    // Where the focus is now, as far as it is known.
    pub(super) fn site_of_focus(&self) -> FocusSite {
        let Some(focus) = self.focus_current() else {
            return FocusSite::default();
        };
        let mirror = self.live.service_ref().mirror();
        FocusSite::new(self.bus.as_str(), ReadingPlace::of(mirror, focus))
    }
}

// The nearest web page around an object, if it is known.
fn page_of(mirror: &Mirror, object: ObjectId) -> Option<ObjectId> {
    find_document(mirror, object, |view| view.role == Role::DocumentWeb)
}

#[cfg(test)]
mod tests {
    use accessible_mirror::{LimitsMirror, interfaces::Interfaces};
    use domain::StateSet;

    use super::*;

    const SENDER: &str = ":1.7";

    // Two windows of a browser: one with two pages, and both with an address bar.
    fn browser() -> Mirror {
        let mut mirror = Mirror::new(LimitsMirror::default()).unwrap();
        mirror.register_application(SENDER).unwrap();
        for (path, parent, role) in [
            ("/one", "/root", Role::Pane),
            ("/two", "/root", Role::Pane),
            ("/one/bar", "/one", Role::Paragraph),
            ("/two/bar", "/two", Role::Paragraph),
            ("/one/page", "/one", Role::DocumentWeb),
            ("/one/other", "/one", Role::DocumentWeb),
            ("/one/page/field", "/one/page", Role::Paragraph),
            ("/one/other/field", "/one/other", Role::Paragraph),
            ("/one/page/frame", "/one/page", Role::DocumentWeb),
            ("/one/page/frame/text", "/one/page/frame", Role::Paragraph),
            ("/circle/a", "/circle/b", Role::DocumentWeb),
            ("/circle/b", "/circle/a", Role::DocumentWeb),
            ("/circle/a/text", "/circle/a", Role::Paragraph),
        ] {
            let mut object = mirror.edit(SENDER, path).unwrap();
            object.index_card("", "", 0, Some((SENDER, parent)));
            object.role(role.input_value());
            object.states(StateSet::default());
            object.interfaces(Interfaces::default());
        }
        mirror
    }

    // Only another page or another window is another place.
    #[test]
    fn a_place_is_a_page_or_else_a_window() {
        let mirror = browser();
        let place = |path| ReadingPlace::of(&mirror, mirror.id_of(SENDER, path).unwrap());
        let field = place("/one/page/field");
        assert!(!field.differs(place("/one/page")));
        assert!(!field.differs(place("/one/bar")));
        assert!(field.differs(place("/one/other/field")));
        assert!(field.differs(place("/two/bar")));
        assert!(place("/one/bar").differs(place("/two/bar")));
        assert!(!field.differs(ReadingPlace::default()));
    }

    // An answer that was asked in a window is not for another one, and what is unknown decides nothing.
    #[test]
    fn another_site_is_another_application_or_window() {
        let mirror = browser();
        let site = |sender, path| {
            let object = mirror.id_of(SENDER, path).unwrap();
            FocusSite::new(sender, ReadingPlace::of(&mirror, object))
        };
        let asked = site(SENDER, "/one/bar");
        assert!(!site(SENDER, "/one/page/field").is_another(&asked));
        assert!(site(SENDER, "/two/bar").is_another(&asked));
        assert!(site(":1.8", "/one/bar").is_another(&asked));
        assert!(!FocusSite::default().is_another(&asked));
    }

    // Two pages that say to be inside each other do not hold the reader.
    #[test]
    fn pages_in_a_circle_have_no_outer_page() {
        let mirror = browser();
        let text = mirror.id_of(SENDER, "/circle/a/text").unwrap();
        assert!(ReadingPlace::of(&mirror, text).page.is_some());
        assert!(ReadingPlace::of_text(&mirror, text).page.is_none());
    }

    // The reading of a page goes on in the page of a frame.
    #[test]
    fn a_frame_is_part_of_its_page_for_a_reading() {
        let mirror = browser();
        let object = |path| mirror.id_of(SENDER, path).unwrap();
        let place = |path| ReadingPlace::of_text(&mirror, object(path));
        let text = place("/one/page/frame/text");
        assert!(!text.differs(place("/one/page/field")));
        assert!(text.differs(place("/one/other/field")));
        let own = ReadingPlace::of(&mirror, object("/one/page/frame/text"));
        assert!(own.differs(ReadingPlace::of(&mirror, object("/one/page/field"))));
    }
}
