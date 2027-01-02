//! Handle native Gecko menus that open without activating another window.

use application_layer::queries::AttributeQueries;
use std::collections::VecDeque;

use crate::applications::AppQueries;
use accessible_mirror::{
    Mirror,
    navigation_target::{find_document, web_document},
};
use domain::{AccessibleEvent, ObjectId, ReferenceObject, Role, State, object_current};

use super::ReaderLoop;

// Identify the application from its declared toolkit.
pub(super) fn is_gecko(service: &AppQueries, bus: &str) -> bool {
    service
        .label_of(bus)
        .and_then(|label| label.toolkit())
        .is_some_and(|toolkit| toolkit.eq_ignore_ascii_case("Gecko"))
}

/// Objects of a page whose attributes were asked again when they had the focus.
const CONFIRMED: usize = 64;

/// The last objects whose attributes are complete.
#[derive(Default)]
pub(super) struct ConfirmedAttributes(VecDeque<ObjectId>);

impl ConfirmedAttributes {
    // Note an object, and tell whether it was not there.
    fn note(&mut self, object: ObjectId) -> bool {
        if self.0.contains(&object) {
            return false;
        }
        if self.0.len() == CONFIRMED {
            self.0.pop_front();
        }
        self.0.push_back(object);
        true
    }

    /// Forgets them when a page starts or ends its load: an answer of before may lack something.
    pub(super) fn forget(&mut self) {
        self.0.clear();
    }
}

impl ReaderLoop {
    // Ask again for the attributes of an object of Firefox the first time that it has the focus.
    // While a page loads Firefox answers without the ones of ARIA, and says nothing when it has
    // them.
    pub(super) fn doubt_early_attributes(&mut self) {
        let service = self.desk.live.service_ref();
        let mirror = service.mirror();
        let Some(object) = mirror.id_of(self.desk.bus.as_str(), self.desk.path.as_str()) else {
            return;
        };
        if is_gecko(service, self.desk.bus.as_str())
            && web_document(mirror, object).is_some()
            && self.announcement.confirmed_attributes.note(object)
        {
            self.desk.live.service().doubt_attributes(object);
        }
    }
}

// Leave web menus to the document and ignore closed or stale popups.
pub(super) fn menu_shown(
    service: &AppQueries,
    event: &AccessibleEvent<'_>,
    focus_source: ReferenceObject<'_>,
) -> bool {
    let source = event.source;
    if !event.turns(State::VisibleInScreen, true) || !is_gecko(service, source.sender) {
        return false;
    }
    let mirror = service.mirror();
    let Some(focus) = mirror.id_of(focus_source.sender, focus_source.path) else {
        return false;
    };
    mirror
        .id_of(source.sender, source.path)
        .and_then(|id| mirror.accessible_object(id))
        .is_some_and(|view| {
            matches!(view.as_domain().role, Role::Menu | Role::MenuPopup)
                && object_current(view.states)
                && view.states.includes(State::VisibleInScreen)
                && is_native_menu(mirror, view.id, focus)
        })
}

// Stop at a web document before considering the browser frame.
pub(super) fn is_native_menu(mirror: &Mirror, menu: ObjectId, focus: ObjectId) -> bool {
    let Some(frame) = find_document(mirror, menu, |view| {
        matches!(view.role, Role::Pane | Role::DocumentWeb)
    }) else {
        return false;
    };
    mirror
        .accessible_object(frame)
        .is_some_and(|view| view.role == Role::Pane)
        && (frame == focus
            || application_layer::known_objects::ancestry::ancestor_check(mirror, frame, focus))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Each object is asked again once, until many others have had the focus.
    #[test]
    fn attributes_are_asked_again_once() {
        let object = |id| ObjectId::new(id).unwrap();
        let mut confirmed = ConfirmedAttributes::default();
        assert!(confirmed.note(object(1)) && !confirmed.note(object(1)));
        for id in 2..=65 {
            assert!(confirmed.note(object(id)));
        }
        assert!(confirmed.note(object(1)));
        assert_eq!(confirmed.0.len(), CONFIRMED);
        confirmed.forget();
        assert!(confirmed.note(object(1)));
    }
}
