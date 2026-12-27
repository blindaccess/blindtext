//! Says the chosen item when the selection changes without moving focus.
//!
//! Also says the new page tab when a tab list of the focused application changes its
//! selection: Firefox keeps the focus on its single address bar across tabs (f23.007).

use std::error::Error;
use std::fmt::Write as _;

use domain::{ClassAnnouncement, Role, TextFixed};
use infrastructure_atspi::input_event::ReferenceObject;
use infrastructure_atspi::mirror::Mirror;
use infrastructure_atspi::navigation_target::desktop_window;
use infrastructure_atspi::service::{
    RelatedNameState, RequestNameRelated, RequestSelectedChild, SelectedChildReply, ServiceMirror,
};

use super::super::{ReaderLoop, overview::name_application, relations::Destination};

const REFERENCE_BYTES: usize = 256;
const NAME_BYTES: usize = 256;
// A GTK3 combo box is the grandparent of the button that receives focus.
const ANCESTOR_LEVELS: usize = 4;

/// The last choice of a known owner, and the one of an owner that is asked what it is. That one may be
/// nothing that the user wants to hear, so it does not take the place of the other until it answers.
#[derive(Default)]
pub(in super::super) struct SelectionChange {
    choices: [Option<Choice>; 2],
    /// The choices that came so far.
    arrived: u32,
}

struct Choice {
    step: ChoiceStep,
    /// The focus when the choice changed, which the user may leave before its name comes.
    focus: Option<Destination>,
    /// The object that has the choice.
    owner: Option<Destination>,
    order: u32,
}

impl SelectionChange {
    // Leave the choices that are older than this one.
    fn supersede(&mut self, service: &mut ServiceMirror, order: u32) {
        for slot in &mut self.choices {
            if let Some(mut old) = slot.take_if(|choice| choice.order < order) {
                cancel_step(service, &mut old.step);
            }
        }
    }
}

// Tell whether an object is known to be in another window than the focus.
fn is_in_another_window(mirror: &Mirror, focus: (&str, &str), owner: (&str, &str)) -> bool {
    let window_of = |(bus, path)| desktop_window(mirror, mirror.id_de(bus, path)?);
    window_of(focus)
        .zip(window_of(owner))
        .is_some_and(|(focused, other)| focused != other)
}

// Go from the chosen child to its name, unless it already has the focus.
fn follow_child(
    service: &mut ServiceMirror,
    mut step: ChoiceStep,
    focus: (&str, &str),
) -> Option<ChoiceStep> {
    let ChoiceStep::Child { request, bus } = &mut step else {
        return Some(step);
    };
    let bus = bus.as_str();
    let mut path = TextFixed::<REFERENCE_BYTES>::new_item();
    match service.advance_selected_child(request, bus, &mut path) {
        Ok(SelectedChildReply::Pending) => return Some(step),
        Ok(SelectedChildReply::Found) if (bus, path.as_str()) != focus => {}
        _ => return None,
    }
    let mut request = RequestNameRelated::new_item();
    let started = service.start_name_related(&mut request, bus, path.as_str());
    started.is_ok().then(|| ChoiceStep::Name {
        request,
        chromium: is_chromium(service.mirror(), bus),
    })
}

// The objects that have the focus inside, from the nearest one.
fn ancestors_of<'m>(
    mirror: &'m Mirror,
    mut current: (&'m str, &'m str),
) -> [Option<(&'m str, &'m str)>; ANCESTOR_LEVELS] {
    let mut ancestors = [None; ANCESTOR_LEVELS];
    for slot in &mut ancestors {
        let Some(parent) = mirror.parent_of(current.0, current.1) else {
            break;
        };
        *slot = Some(parent);
        current = parent;
    }
    ancestors
}

enum ChoiceStep {
    Child {
        request: Box<RequestSelectedChild>,
        bus: TextFixed<REFERENCE_BYTES>,
    },
    Name {
        request: RequestNameRelated,
        chromium: bool,
    },
}

impl ReaderLoop {
    /// Requests the chosen child of the focus or of an ancestor if the batch brings a selection
    /// change.
    pub(super) fn start_selection_change(&mut self) {
        if self.bus.is_empty() {
            return;
        }
        let service = self.live.service();
        let mirror = service.mirror();
        let focus = (self.bus.as_str(), self.file_path.as_str());
        let ancestors = ancestors_of(mirror, focus);
        let mut sources = [None, None];
        let mut arrived = self.announcement.selection_change.arrived;
        for (event, _) in self.verification_batch.displayable() {
            if (event.class_kind, event.value_type) != ("Object", "SelectionChanged") {
                continue;
            }
            let from = event.accessible_object;
            if let Some(scope) = selection_scope(mirror, focus, &ancestors, from) {
                let place = usize::from(matches!(scope, SelectionScope::Asked(_)));
                arrived = arrived.wrapping_add(1);
                sources[place] = Some((from, scope, arrived));
            }
        }
        let selection = &mut self.announcement.selection_change;
        selection.arrived = arrived;
        for (slot, source) in selection.choices.iter_mut().zip(sources) {
            let Some((owner, scope, order)) = source else {
                continue;
            };
            if let Some(mut old) = slot.take() {
                cancel_step(service, &mut old.step);
            }
            *slot = start_choice(service, owner, scope).map(|step| Choice {
                step,
                focus: Destination::desde(ReferenceObject {
                    sender: focus.0,
                    file_path: focus.1,
                }),
                owner: Destination::desde(owner),
                order,
            });
        }
    }

    /// Goes from the chosen child to its name and says it, unless focus is already on it.
    pub(super) fn advance_selection_change(&mut self) -> Result<(), Box<dyn Error>> {
        for index in 0..self.announcement.selection_change.choices.len() {
            if let Some(choice) = self.announcement.selection_change.choices[index].take() {
                let choice = self.advance_choice(choice)?;
                self.announcement.selection_change.choices[index] = choice;
            }
        }
        Ok(())
    }

    // Take a choice a step further, and give it back if it is not finished.
    fn advance_choice(&mut self, mut choice: Choice) -> Result<Option<Choice>, Box<dyn Error>> {
        let focus = (self.bus.as_str(), self.file_path.as_str());
        let asked_from = choice.focus.as_ref().map(Destination::reference);
        let is_same_focus =
            asked_from.is_some_and(|asked| (asked.sender, asked.file_path) == focus);
        let owner = choice.owner.as_ref().map(Destination::reference);
        let service = self.live.service();
        // The window of the owner may only be known by now.
        let is_elsewhere = owner.is_some_and(|owner| {
            is_in_another_window(service.mirror(), focus, (owner.sender, owner.file_path))
        });
        if !is_same_focus || is_elsewhere {
            cancel_step(service, &mut choice.step);
            return Ok(None);
        }
        match &mut choice.step {
            ChoiceStep::Child { .. } => {
                let Some(next) = follow_child(service, choice.step, focus) else {
                    return Ok(None);
                };
                choice.step = next;
                if matches!(choice.step, ChoiceStep::Name { .. }) {
                    let selection = &mut self.announcement.selection_change;
                    selection.supersede(service, choice.order);
                }
            }
            ChoiceStep::Name { request, chromium } => {
                let mut name = TextFixed::<NAME_BYTES>::new_item();
                match service.advance_name_related(request, &mut name) {
                    Ok(RelatedNameState::InProgress) => {}
                    Ok(RelatedNameState::Completed) if !name.as_str().trim().is_empty() => {
                        let title = selection_title(name.as_str(), *chromium);
                        let class_kind = self.class_of_choice();
                        self.speak_announcement(title, class_kind)?;
                        return Ok(None);
                    }
                    _ => return Ok(None),
                }
            }
        }
        Ok(Some(choice))
    }

    // A suggestion goes after the letter that brought it; any other choice cuts what sounds.
    fn class_of_choice(&mut self) -> ClassAnnouncement {
        let now = self.indicator.now_ns();
        if self.follows_last_answer(now) {
            return ClassAnnouncement::ContinuationFocus;
        }
        ClassAnnouncement::Focus
    }

    /// Discards the request from the previous connection.
    pub(super) fn discard_selection_change(&mut self) {
        let selection = &mut self.announcement.selection_change;
        for slot in &mut selection.choices {
            if let Some(mut choice) = slot.take() {
                cancel_step(self.live.service(), &mut choice.step);
            }
        }
    }
}

// Ask for the object that an owner has chosen, or first what the owner is.
fn start_choice(
    service: &mut ServiceMirror,
    owner: ReferenceObject<'_>,
    scope: SelectionScope,
) -> Option<ChoiceStep> {
    let mut bus = TextFixed::new_item();
    let _ = bus.write_str(owner.sender);
    if bus.trimmed() {
        return None;
    }
    let mut request = Box::new(RequestSelectedChild::new_item());
    let started = match scope {
        SelectionScope::Asked(roles) => service.start_browser_selection(&mut request, owner, roles),
        SelectionScope::Local => service.start_selected_child(&mut request, owner, 0),
    };
    started
        .is_ok()
        .then_some(ChoiceStep::Child { request, bus })
}

// Withdraws the in-flight request of a replaced step.
fn cancel_step(service: &mut ServiceMirror, step: &mut ChoiceStep) {
    match step {
        ChoiceStep::Child { request, .. } => service.cancel_selected_child(request),
        ChoiceStep::Name { request, .. } => service.cancel_name_related(request),
    }
}

// Whether the choice is followed at once, or only if its owner answers that it has one of the roles.
#[derive(Clone, Copy)]
enum SelectionScope {
    Local,
    Asked(&'static [Role]),
}

// Keep page content outside the focus chain silent.
fn selection_scope(
    mirror: &Mirror,
    focus: (&str, &str),
    ancestors: &[Option<(&str, &str)>],
    from: ReferenceObject<'_>,
) -> Option<SelectionScope> {
    let place = (from.sender, from.file_path);
    if place == focus || ancestors.contains(&Some(place)) {
        return Some(SelectionScope::Local);
    }
    if from.sender != focus.0 || is_in_another_window(mirror, focus, place) {
        return None;
    }
    let role = mirror
        .id_de(from.sender, from.file_path)
        .and_then(|id| mirror.accessible_object(id))
        .map(|view| view.as_domain().role);
    let roles = browser_roles(mirror, from.sender);
    match role {
        None | Some(Role::Unknown | Role::Invalid) => roles.map(SelectionScope::Asked),
        Some(role) => {
            let is_followed = roles.unwrap_or(&[Role::ListOfTabs]).contains(&role);
            is_followed.then_some(SelectionScope::Local)
        }
    }
}

// What a browser may choose away from the focus. The suggestions of its address bar are not said.
fn browser_roles(mirror: &Mirror, bus: &str) -> Option<&'static [Role]> {
    if is_chromium(mirror, bus) {
        return Some(&[Role::ListOfTabs, Role::Menu, Role::MenuPopup]);
    }
    let name = name_application(mirror, bus)?;
    let is_mozilla = ["firefox", "thunderbird"]
        .iter()
        .any(|browser| name.eq_ignore_ascii_case(browser));
    is_mozilla.then_some(&[Role::ListOfTabs])
}

// Identify the browser from the AT-SPI application root.
fn is_chromium(mirror: &Mirror, bus: &str) -> bool {
    name_application(mirror, bus).is_some_and(|name| {
        ["chromium", "Chromium Web Browser", "Google Chrome"]
            .iter()
            .any(|browser| name.eq_ignore_ascii_case(browser))
    })
}

// Strip only a measured memory suffix reported by Chromium.
fn selection_title(name: &str, chromium: bool) -> &str {
    if chromium
        && let Some((title, suffix)) = name.rsplit_once(" - Memory usage - ")
        && !title.trim().is_empty()
        && let Some((number, unit)) = suffix.split_once(' ')
        && matches!(unit, "KB" | "MB" | "GB")
        && number
            .parse::<f64>()
            .is_ok_and(|value| value.is_finite() && value >= 0.0)
    {
        return title;
    }
    name
}

#[cfg(test)]
mod test_suite {
    use domain::{Role, StateSet};
    use infrastructure_atspi::input_event::ReferenceObject;
    use infrastructure_atspi::mirror::interfaces::Interfaces;
    use infrastructure_atspi::mirror::{LimitsMirror, Mirror};

    use infrastructure_atspi::traversal_live::PATH_ROOT;

    use super::super::super::test_events::mirror_with;
    use super::{SelectionScope, selection_scope, selection_title};

    // Another window of the same application may change its tab while the user is in this one.
    #[test]
    fn only_the_tabs_of_the_focused_window_are_said() {
        const BUS: &str = ":1.7";
        let mut mirror = Mirror::new_item(LimitsMirror::default()).unwrap();
        mirror.register_application(BUS).unwrap();
        for (path, role, parent) in [
            ("/root", Role::ApplicationInstance, "/registry"),
            ("/one", Role::Pane, "/root"),
            ("/one/tabs", Role::ListOfTabs, "/one"),
            ("/one/dialog", Role::Dialog, "/one"),
            ("/one/entry", Role::FieldOfText, "/one/dialog"),
            ("/two", Role::Pane, "/root"),
            ("/two/tabs", Role::ListOfTabs, "/two"),
        ] {
            let mut object = mirror.edit(BUS, path).unwrap();
            object.index_card("", "", 1, Some((BUS, parent)));
            object.role(role.input_value());
            object.states(StateSet::default());
            object.interfaces(Interfaces::default());
        }
        for (path, expected) in [("/one/tabs", true), ("/two/tabs", false)] {
            let from = ReferenceObject {
                sender: BUS,
                file_path: path,
            };
            let scope = selection_scope(&mirror, (BUS, "/one/entry"), &[], from);
            let is_said = matches!(scope, Some(SelectionScope::Local));
            assert_eq!(is_said, expected, "{path}");
        }
    }

    // Suggestions are silent whether the reader already knows what their list is or has to ask.
    #[test]
    fn a_browser_says_the_same_choices_before_and_after_its_objects_are_known() {
        const BUS: &str = ":1.7";
        for (application, role, expected) in [
            ("Firefox", Role::FrameOfList, false),
            ("Firefox", Role::ListOfTabs, true),
            ("Thunderbird", Role::Menu, false),
            ("Chromium", Role::FrameOfList, false),
            ("Chromium", Role::Menu, true),
        ] {
            for known in [Role::Invalid, Role::Unknown, role] {
                let mut mirror =
                    mirror_with(BUS, PATH_ROOT, application, Role::ApplicationInstance);
                let mut list = mirror.edit(BUS, "/list").unwrap();
                list.index_card("", "", 0, Some((BUS, PATH_ROOT)));
                list.role(known.input_value());
                list.states(StateSet::default());
                list.interfaces(Interfaces::default());
                let from = ReferenceObject {
                    sender: BUS,
                    file_path: "/list",
                };
                let is_said = match selection_scope(&mirror, (BUS, "/entry"), &[], from) {
                    Some(SelectionScope::Local) => true,
                    Some(SelectionScope::Asked(roles)) => roles.contains(&role),
                    None => false,
                };
                assert_eq!(is_said, expected, "{application} {role:?} {known:?}");
            }
        }
    }

    // Preserve ordinary labels and titles from other providers.
    #[test]
    fn chromium_memory_suffix() {
        let name = "Trip choices - Memory usage - 22.7 MB";
        assert_eq!(selection_title(name, true), "Trip choices");
        assert_eq!(selection_title(name, false), name);
        for title in [
            "Memory usage",
            "Trip - Memory usage - high MB",
            "Plan - Memory usage - 4 MB left",
        ] {
            assert_eq!(selection_title(title, true), title);
        }
    }
}
