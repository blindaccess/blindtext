//! What can be kept and said of an object of a page, with what the mirror knows of it now.

use accessible_mirror::{
    Mirror, ViewObject,
    live_attributes::is_plain,
    navigation_target::{Privacy, privacy_of, web_document, web_place},
    option_flags,
};
use domain::{ObjectAddress, ObjectId, ReferenceObject, State, WebPlace, object_current};

/// A known object has data in the mirror and not just its path.
#[must_use]
pub fn known(mirror: &Mirror, reference: ReferenceObject<'_>) -> bool {
    mirror
        .id_of(reference.sender, reference.path)
        .and_then(|id| mirror.accessible_object(id))
        .is_some()
}

/// Tells whether the application said that what is known of an object is old.
#[must_use]
pub fn is_stale(mirror: &Mirror, object: ObjectId) -> bool {
    let view = mirror.accessible_object(object);
    view.is_some_and(|view| {
        view.states.includes(State::Stale) && !view.states.includes(State::Obsolete)
    })
}

/// Tells whether nobody doubts what an object is, what is around it nor its way to the page.
#[must_use]
pub fn is_settled(mirror: &Mirror, reference: ReferenceObject<'_>) -> bool {
    let id = mirror.id_of(reference.sender, reference.path);
    let Some(view) = id.and_then(|id| mirror.accessible_object(id)) else {
        return false;
    };
    !view.obsolete(option_flags::OBSOLETE_ROLE)
        && !is_stale(mirror, view.id)
        && web_place(mirror, view.id) != WebPlace::Unknown
        && privacy_of(mirror, view.id) != Privacy::InDoubt
}

/// The mirror may only have the name that an object had before, and an alert is said by its name.
#[must_use]
pub fn has_old_name(mirror: &Mirror, reference: ReferenceObject<'_>) -> bool {
    mirror
        .id_of(reference.sender, reference.path)
        .and_then(|id| mirror.accessible_object(id))
        .is_some_and(|view| view.obsolete(option_flags::OBSOLETE_NAME))
}

/// Copies the reference of an object, to ask about it without lending the mirror.
#[must_use]
pub fn address_of(mirror: &Mirror, object: ObjectId) -> Option<ObjectAddress> {
    let (sender, path) = mirror.reference(object)?;
    ObjectAddress::from_reference(ReferenceObject { sender, path })
}

/// Checks current role, origin and scope before retaining text from an event.
#[must_use]
pub fn permitted_source(
    mirror: &Mirror,
    document: ObjectId,
    reference: ReferenceObject<'_>,
) -> Option<ObjectId> {
    let id = mirror.id_of(reference.sender, reference.path)?;
    let is_public = is_known_public(mirror, reference);
    (is_public && web_document(mirror, id) == Some(document)).then_some(id)
}

/// Tells whether the words of an object can be kept, wherever it is.
#[must_use]
pub fn is_known_public(mirror: &Mirror, reference: ReferenceObject<'_>) -> bool {
    mirror
        .id_of(reference.sender, reference.path)
        .and_then(|id| mirror.accessible_object(id).map(|view| (id, view)))
        .is_some_and(|(id, view)| allows_text(view) && privacy_of(mirror, id) == Privacy::Public)
}

/// Excludes password fields, editors and objects of unknown role.
#[must_use]
pub fn allows_text(view: ViewObject<'_>) -> bool {
    object_current(view.states)
        && !view.obsolete(option_flags::OBSOLETE_ROLE)
        && !view.role.is_private()
        && !view.states.includes(State::Editable)
}

/// The object of a reference, if what is known of it does not name any live region.
#[must_use]
pub fn plain_object(mirror: &Mirror, object: ReferenceObject<'_>) -> Option<ObjectId> {
    let view = mirror.accessible_object(mirror.id_of(object.sender, object.path)?)?;
    is_plain(mirror, &view).then_some(view.id)
}

/// Tells whether an object is a page of this application.
#[must_use]
pub fn is_page_of(mirror: &Mirror, bus: &str, page: ObjectId) -> bool {
    let reference = mirror.reference(page);
    reference.is_some_and(|(sender, _)| sender == bus) && web_document(mirror, page) == Some(page)
}

/// Tells whether what an object said can still be heard. A page may take a message away at once,
/// but its object may also have gone to another page or have become something else.
#[must_use]
pub fn is_still_public(mirror: &Mirror, document: ObjectId, source: ObjectId) -> bool {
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
mod test_suite {
    use accessible_mirror::test_objects::{declare_old, web_page};
    use domain::{Role, StateSet};

    use super::*;

    const SENDER: &str = ":1.7";

    // No event tells that a paragraph is up to date again, so it is asked before its changes are left.
    #[test]
    fn a_stale_object_is_asked_again() {
        let object = |path| ReferenceObject {
            sender: SENDER,
            path,
        };
        let mut mirror = web_page(SENDER, "/page", &["/old", "/other"]);
        let document = mirror.id_of(SENDER, "/page").unwrap();
        let mut states = StateSet::default();
        states.insert_item(State::Stale);
        mirror.edit(SENDER, "/old").unwrap().states(states);
        assert!(!is_settled(&mirror, object("/old")) && is_settled(&mirror, object("/other")));
        assert!(permitted_source(&mirror, document, object("/old")).is_none());
        mirror
            .edit(SENDER, "/old")
            .unwrap()
            .states(StateSet::default());
        assert!(is_settled(&mirror, object("/old")));
        assert!(permitted_source(&mirror, document, object("/old")).is_some());
    }

    // Nothing is read from an object that may be a password or be in another page until it is asked
    // again, and never from one inside a password.
    #[test]
    fn a_doubt_around_an_object_is_asked_first() {
        let object = |file_path| ReferenceObject {
            sender: SENDER,
            path: file_path,
        };
        for property in ["accessible-role", "accessible-parent"] {
            let mut mirror = web_page(SENDER, "/page", &["/box", "/text"]);
            {
                let mut text = mirror.edit(SENDER, "/text").unwrap();
                text.index_card("", "", 0, Some((SENDER, "/box")));
            }
            let document = mirror.id_of(SENDER, "/page").unwrap();
            assert!(is_settled(&mirror, object("/text")));
            for path in ["/text", "/box"] {
                let mut mirror = web_page(SENDER, "/page", &["/box", "/text"]);
                {
                    let mut text = mirror.edit(SENDER, "/text").unwrap();
                    text.index_card("", "", 0, Some((SENDER, "/box")));
                }
                declare_old(&mut mirror, SENDER, path, property);
                assert!(!is_settled(&mirror, object("/text")), "{path} {property}");
            }
            let mut parent = mirror.edit(SENDER, "/box").unwrap();
            parent.role(Role::FieldOfPassword.number());
            assert!(is_settled(&mirror, object("/text")));
            assert!(permitted_source(&mirror, document, object("/text")).is_none());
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
