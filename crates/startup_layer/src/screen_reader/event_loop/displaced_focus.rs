//! Goes back to the control that an empty panel of a Gecko window has hidden.
//!
//! Thunderbird and Firefox give the focus to a panel of GTK when a window opens, sometimes after
//! the control that really has it. Such a panel is ignored, but one that is not in the mirror yet
//! looks like any other new control until its answers come. There may be several of them.

use std::error::Error;
use std::fmt::Write as _;

use domain::{ObjectId, State, object_current};
use infrastructure_atspi::input_event::ReferenceObject;
use infrastructure_atspi::mirror::Mirror;
use infrastructure_atspi::navigation_target::enclosing_window;

use super::ReaderLoop;
use super::overview::is_focus_placeholder;
use super::relations::Destination;

/// Controls that are kept, which is more than the panels that a window has been seen to focus.
const HIDDEN_CONTROLS: usize = 4;

/// The controls that lost their place to objects that nobody knew, from the first to the last.
pub(super) struct HiddenControls(Vec<Destination>);

impl HiddenControls {
    pub(super) fn new_item() -> Self {
        Self(Vec::with_capacity(HIDDEN_CONTROLS))
    }

    pub(super) fn clear(&mut self) {
        self.0.clear();
    }

    const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    // Keep the control that loses its place, if nobody knows yet what the new object is.
    pub(super) fn note(
        &mut self,
        mirror: &Mirror,
        control: ReferenceObject<'_>,
        new: ReferenceObject<'_>,
    ) {
        let is_known = |object: ReferenceObject<'_>| {
            mirror
                .id_de(object.sender, object.file_path)
                .is_some_and(|id| mirror.accessible_object(id).is_some())
        };
        // Only an object without a card may be one more panel, before or after this one.
        if control.sender != new.sender || is_known(new) || is_known(control) {
            self.clear();
        }
        if control.sender != new.sender || is_known(new) {
            return;
        }
        if self.0.len() == HIDDEN_CONTROLS {
            // The first one is the control that was really there.
            self.0.remove(1);
        }
        self.0.extend(Destination::desde(control));
    }

    // Take the last control that is not known to be a panel too.
    fn take_last(
        &mut self,
        mirror: &Mirror,
        is_panel: impl Fn(ObjectId) -> bool,
    ) -> Option<Destination> {
        while let Some(control) = self.0.pop() {
            let reference = control.reference();
            let id = mirror.id_de(reference.sender, reference.file_path);
            if !id.is_some_and(&is_panel) {
                return Some(control);
            }
        }
        None
    }
}

// Tell whether a control still has the focus in the window of the panel, because a window that has
// just opened hides the control of the one before. One that was already said needs both windows known.
fn takes_back(
    mirror: &Mirror,
    control: ObjectId,
    panel: Option<ObjectId>,
    is_announced: bool,
) -> bool {
    let has_focus = mirror
        .accessible_object(control)
        .is_none_or(|view| object_current(view.states) && view.states.includes(State::Focused));
    let window = enclosing_window(mirror, control);
    let in_front = panel.and_then(|id| enclosing_window(mirror, id));
    let is_there = match (window, in_front) {
        (Some(window), Some(in_front)) => window == in_front,
        _ => !is_announced,
    };
    has_focus && is_there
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
        let panel = mirror.id_de(bus, self.file_path.as_str());
        let Some(id) = panel.filter(|id| mirror.accessible_object(*id).is_some()) else {
            // The application has not answered yet.
            return Ok(());
        };
        if !is_panel(id) {
            self.announcement.displaced.clear();
            return Ok(());
        }
        let Some(control) = self.announcement.displaced.take_last(mirror, is_panel) else {
            return Ok(());
        };
        let reference = control.reference();
        let announced = self.announcement.couple.map(|(_, object)| object);
        // A control that nobody has asked about yet has only just taken the focus.
        let returns = mirror
            .id_de(reference.sender, reference.file_path)
            .is_none_or(|id| takes_back(mirror, id, panel, announced == Some(id)));
        if !returns {
            self.announcement.displaced.clear();
            return Ok(());
        }
        self.file_path.clear();
        let _ = self.file_path.write_str(control.file_path.as_str());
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
        let mut mirror = Mirror::new_item(LimitsMirror::default()).unwrap();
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

    fn reference(file_path: &str) -> ReferenceObject<'_> {
        ReferenceObject {
            sender: SENDER,
            file_path,
        }
    }

    // Follow the focus through these objects, and tell where it goes when the last one is a panel.
    fn back_from(mirror: &Mirror, path: &[&str], panels: &[&str]) -> Vec<String> {
        let mut hidden = HiddenControls::new_item();
        for pair in path.windows(2) {
            hidden.note(mirror, reference(pair[0]), reference(pair[1]));
        }
        let panels: Vec<_> = panels
            .iter()
            .map(|path| mirror.id_de(SENDER, path))
            .collect();
        let mut back = Vec::new();
        while let Some(control) = hidden.take_last(mirror, |id| panels.contains(&Some(id))) {
            back.push(control.file_path.as_str().to_owned());
        }
        back
    }

    // Only an object that nobody knows may be an empty panel.
    #[test]
    fn a_control_is_kept_until_the_new_one_is_known() {
        let mirror = windows();
        let hidden = |new| back_from(&mirror, &["/mail/body", new], &[]);
        assert_eq!(hidden("/new"), ["/mail/body"]);
        assert_eq!(hidden("/mail/panel").len(), 0);
    }

    // Two panels in a row do not hide the control that was there before both.
    #[test]
    fn several_panels_give_back_the_first_control() {
        let mirror = windows();
        let path = ["/mail/body", "/one", "/two"];
        assert_eq!(back_from(&mirror, &path, &[]), ["/one", "/mail/body"]);
        // however many they are
        let path = ["/mail/body", "/1", "/2", "/3", "/4", "/5", "/6"];
        let back = back_from(&mirror, &path, &[]);
        assert_eq!(back.first().map(String::as_str), Some("/5"));
        assert_eq!(back.last().map(String::as_str), Some("/mail/body"));
        // the first panel has its card by now
        let mut mirror = windows();
        mirror
            .edit(SENDER, "/one")
            .unwrap()
            .index_card("", "", 0, None);
        let path = ["/mail/body", "/one", "/two"];
        assert_eq!(back_from(&mirror, &path, &["/one"]), ["/mail/body"]);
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
        let object = |path| mirror.id_de(SENDER, path).unwrap();
        let panel = Some(object("/spelling/panel"));
        assert!(takes_back(&mirror, object("/spelling/new"), panel, false));
        assert!(!takes_back(&mirror, object("/spelling/old"), panel, false));
        for is_announced in [true, false] {
            assert!(!takes_back(
                &mirror,
                object("/mail/body"),
                panel,
                is_announced
            ));
        }
        let own = Some(object("/mail/panel"));
        assert!(takes_back(&mirror, object("/mail/body"), own, true));
    }
}
