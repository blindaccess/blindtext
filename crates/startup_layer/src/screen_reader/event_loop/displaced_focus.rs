//! Goes back to the control that an empty panel of a Gecko window has hidden.

use std::error::Error;
use std::fmt::Write as _;

use application_layer::hidden_controls::{FocusedObject, HiddenState};
use domain::{ObjectId, ReferenceObject, State, object_current};
use infrastructure_atspi::mirror::Mirror;
use infrastructure_atspi::navigation_target::enclosing_window;

use super::ReaderLoop;
use super::overview::is_focus_placeholder;

/// Reads whether the mirror knows what an object is.
pub(super) fn focused_object<'a>(
    mirror: &Mirror,
    reference: ReferenceObject<'a>,
) -> FocusedObject<'a> {
    let id = mirror.id_of(reference.sender, reference.file_path);
    FocusedObject {
        reference,
        is_known: id.is_some_and(|id| mirror.accessible_object(id).is_some()),
    }
}

// Read what the mirror knows of a hidden control and of the window of the panel.
fn hidden_state(
    mirror: &Mirror,
    control: ObjectId,
    panel: Option<ObjectId>,
    is_announced: bool,
) -> HiddenState {
    let has_focus = |view: domain::StateSet| object_current(view) && view.includes(State::Focused);
    HiddenState {
        has_focus: mirror
            .accessible_object(control)
            .is_none_or(|view| has_focus(view.states)),
        window: enclosing_window(mirror, control),
        panel_window: panel.and_then(|id| enclosing_window(mirror, id)),
        is_announced,
    }
}

impl ReaderLoop {
    /// Leaves an empty panel for the control that it hid, and says it if nobody did.
    pub(super) fn leave_empty_panel(&mut self) -> Result<(), Box<dyn Error>> {
        if self.announcement.displaced.is_empty() {
            return Ok(());
        }
        let service = self.live.service_ref();
        let (mirror, bus) = (service.mirror(), self.bus.as_str());
        let is_panel = |id| {
            mirror
                .accessible_object(id)
                .is_some_and(|view| is_focus_placeholder(service, bus, &view.as_domain()))
        };
        let panel = mirror.id_of(bus, self.file_path.as_str());
        let Some(id) = panel.filter(|id| mirror.accessible_object(*id).is_some()) else {
            // The application has not answered yet.
            return Ok(());
        };
        if !is_panel(id) {
            self.announcement.displaced.clear();
            return Ok(());
        }
        let is_hidden_panel = |object: ReferenceObject<'_>| {
            let id = mirror.id_of(object.sender, object.file_path);
            id.is_some_and(is_panel)
        };
        let Some(control) = self.announcement.displaced.take_last(is_hidden_panel) else {
            return Ok(());
        };
        let reference = control.as_reference();
        let announced = self.announcement.last_focus.place();
        // A control that nobody has asked about yet has only just taken the focus.
        let returns = mirror
            .id_of(reference.sender, reference.file_path)
            .is_none_or(|id| {
                let is_announced = announced.is_some_and(|last| last.object == id);
                hidden_state(mirror, id, panel, is_announced).takes_back()
            });
        if !returns {
            self.announcement.displaced.clear();
            return Ok(());
        }
        self.file_path.clear();
        let _ = self.file_path.write_str(control.as_reference().file_path);
        let now = self.indicator.now_ns();
        self.speak(now, now, None)
    }
}

#[cfg(test)]
mod tests {
    use domain::{Role, StateSet};
    use infrastructure_atspi::mirror::LimitsMirror;
    use infrastructure_atspi::mirror::interfaces::Interfaces;

    use super::*;

    const SENDER: &str = ":1.7";

    // Two windows, each one with a field that says to have the focus and an empty panel.
    fn windows() -> Mirror {
        let mut mirror = Mirror::new(LimitsMirror::default()).unwrap();
        mirror.register_application(SENDER).unwrap();
        let mut focused = StateSet::default();
        focused.insert_item(State::Focused);
        for (path, parent, role, states) in [
            ("/mail", "/root", Role::Pane, StateSet::default()),
            ("/mail/body", "/mail", Role::FieldOfText, focused),
            ("/mail/panel", "/mail", Role::Panel, focused),
            ("/spelling", "/root", Role::Pane, StateSet::default()),
            ("/spelling/panel", "/spelling", Role::Panel, focused),
            (
                "/spelling/old",
                "/spelling",
                Role::FieldOfText,
                StateSet::default(),
            ),
        ] {
            let mut object = mirror.edit(SENDER, path).unwrap();
            object.index_card("", "", 0, Some((SENDER, parent)));
            object.role(role.input_value());
            object.states(states);
            object.interfaces(Interfaces::default());
        }
        mirror
    }

    // The new field of the window comes back, and the one of the window before does not.
    #[test]
    fn a_panel_gives_the_focus_back_in_its_window() {
        let mut mirror = windows();
        mirror.expect_answers(
            infrastructure_atspi::mirror::Question::default(),
            SENDER,
            "/spelling/new",
        );
        let object = |path| mirror.id_of(SENDER, path).unwrap();
        let takes_back = |control, panel, is_announced| {
            hidden_state(&mirror, control, panel, is_announced).takes_back()
        };
        let panel = Some(object("/spelling/panel"));
        assert!(takes_back(object("/spelling/new"), panel, false));
        assert!(!takes_back(object("/spelling/old"), panel, false));
        for is_announced in [true, false] {
            assert!(!takes_back(object("/mail/body"), panel, is_announced));
        }
        let own = Some(object("/mail/panel"));
        assert!(takes_back(object("/mail/body"), own, true));
    }
}
