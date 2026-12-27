//! Chooses what receives the arrows when a web object is focused.

use domain::{ObjectId, Role, State, StateSet};

// The document delimits the manual selection of the mode.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct WebFocus {
    pub(super) document: ObjectId,
    pub(super) object: ObjectId,
    pub(super) native_keys: bool,
}

// Keeps the manual selection while there is no other active document.
#[derive(Default)]
pub(super) struct WebMode {
    focus: Option<WebFocus>,
    pinned_navigation: Option<(ObjectId, bool)>,
}

impl WebMode {
    // Return the last focus observed by the web navigation mode.
    pub(super) fn current_focus(&self) -> Option<WebFocus> {
        self.focus
    }

    // Recalculates the arrow destination when the focus context changes.
    pub(super) fn observe(&mut self, focus: Option<WebFocus>) -> Option<bool> {
        let previous = self.focus;
        if previous == focus {
            return None;
        }
        if let Some(focus) = focus
            && self
                .pinned_navigation
                .is_some_and(|(document, _)| document != focus.document)
        {
            self.pinned_navigation = None;
        }
        self.focus = focus;
        Some(focus.is_some_and(|focus| {
            self.pinned_navigation
                .map_or(!focus.native_keys, |(_, navigation)| navigation)
        }))
    }

    // Sets the explicit selection until leaving the document.
    pub(super) fn pin(&mut self, focus: WebFocus, navigation: bool) {
        self.focus = Some(focus);
        self.pinned_navigation = Some((focus.document, navigation));
    }
}

// Leaves the arrows on operable controls and editing regions.
pub(super) fn uses_native_keys(role: Role, states: StateSet) -> bool {
    states.includes(State::Editable)
        || matches!(
            role,
            Role::Autocompletado
                | Role::BarOfDisplacement
                | Role::ButtonOfOption
                | Role::ButtonOfToggle
                | Role::ButtonWithMenu
                | Role::CheckboxOfVerification
                | Role::ControlButton
                | Role::ControlSlider
                | Role::Dial
                | Role::ElementOfList
                | Role::ElementOfMenu
                | Role::ElementOfTree
                | Role::FieldNumeric
                | Role::FieldOfPassword
                | Role::FieldOfText
                | Role::FrameCombined
                | Role::FrameOfList
                | Role::ListOfTabs
                | Role::Menu
                | Role::MenuPopup
                | Role::Tab
                | Role::TableInTree
                | Role::Tree
        )
}
