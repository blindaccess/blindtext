//! What the mirror knows of the object that has the focus.

use accessible_mirror::{
    navigation_target::{Privacy, nearest_window, privacy_of},
    option_flags,
};
use application_layer::spoken_focus::FocusPlace;
use domain::{ObjectId, State, is_role_window, object_current};

use super::super::ReaderLoop;
use super::FocusAnnounced;

impl ReaderLoop {
    /// the current focus: its window, its object, and whether the object is a window, without
    /// reserving.
    ///
    /// the window is the nearest ancestor with a window role; if the object has no window above it,
    /// it is the object itself.
    pub(super) fn window_and_object(&mut self) -> Option<FocusAnnounced> {
        let mirror = self.desk.live.service_ref().mirror();
        let accessible_object = mirror.id_of(self.desk.bus.as_str(), self.desk.path.as_str())?;
        let view = mirror.accessible_object(accessible_object)?;
        let window = nearest_window(mirror, accessible_object).unwrap_or(view);
        Some(FocusAnnounced {
            place: FocusPlace {
                window: window.id,
                object: accessible_object,
                is_window: is_role_window(view.role),
            },
            current_state: object_current(view.states) && !window.states.includes(State::Minimized),
        })
    }

    // The window of the focus, once the mirror knows it.
    pub(in super::super) fn pane_of_focus(&mut self) -> Option<ObjectId> {
        self.window_and_object().map(|focus| focus.place.window)
    }

    pub(in super::super) fn focus_current(&self) -> Option<ObjectId> {
        let mirror = self.desk.live.service_ref().mirror();
        let id = mirror.id_of(self.desk.bus.as_str(), self.desk.path.as_str())?;
        let accessible_object = mirror.accessible_object(id)?;
        let descendant_active = self
            .announcement
            .descendant
            .origin_state()
            .and_then(|origin_state| mirror.accessible_object(origin_state))
            .is_some_and(|origin_state| object_current(origin_state.states))
            && !self.is_descendant_elsewhere();
        let window_disabled = self.window_of_focus_disabled();
        (object_current(accessible_object.states)
            && (accessible_object.states.includes(State::Focused) || descendant_active)
            && !window_disabled)
            .then_some(id)
    }

    /// Tells whether the object of the last focus is known not to have it any more.
    pub(in super::super) fn has_lost_focus(&self) -> bool {
        let mirror = self.desk.live.service_ref().mirror();
        let object = mirror.id_of(self.desk.bus.as_str(), self.desk.path.as_str());
        let view = object.and_then(|id| mirror.accessible_object(id));
        // without its states nobody can tell
        let is_known = view.is_some_and(|view| !view.obsolete(option_flags::OBSOLETE_STATES));
        self.window_of_focus_disabled() || is_known && self.focus_current().is_none()
    }

    /// Tells whether the focus and what it is in are known to be public now.
    pub(in super::super) fn is_focus_public(&self) -> bool {
        let mirror = self.desk.live.service_ref().mirror();
        self.focus_current()
            .is_some_and(|focus| privacy_of(mirror, focus) == Privacy::Public)
    }

    /// Tells whether the focus, or something around it, is a password or may be one now.
    pub(in super::super) fn is_focus_private(&self) -> bool {
        let mirror = self.desk.live.service_ref().mirror();
        mirror
            .id_of(self.desk.bus.as_str(), self.desk.path.as_str())
            .is_some_and(|focus| privacy_of(mirror, focus) != Privacy::Public)
    }
}
