//! Says the application that GNOME Shell's switcher chooses with Alt+Tab.

use std::error::Error;
use std::time::{Duration, Instant};

use domain::{ClassAnnouncement, Role, TextFixed, is_gnome_shell};
use infrastructure_atspi::input_event::{AtspiEvent, ReferenceObject};
use infrastructure_atspi::mirror::Mirror;
use infrastructure_atspi::service::{
    ObjectChildReply, RelatedNameState, RequestNameRelated, RequestObjectChild, ServiceMirror,
};

use super::super::{ReaderLoop, overview::name_application, relations::Destination};
use super::unsaid::Scope;

const REFERENCE_BYTES: usize = 256;
const NAME_BYTES: usize = 256;
// The switcher button keeps a panel with the icon first and the name label after.
const LABEL_PATH: [i32; 2] = [0, 1];

/// How long a choice waits to be asked. Its application may not be known yet, and the desktop has no
/// room for another question while its switcher opens.
const LONGEST_WAIT: Duration = Duration::from_secs(3);

#[derive(Default)]
pub(in super::super) struct AppSwitcher {
    /// The last choice, until its name is on its way.
    choice: Option<(Destination, Instant)>,
    step: Option<Box<SwitcherStep>>,
}

enum SwitcherStep {
    Label {
        request: RequestObjectChild,
        bus: String,
        depth: usize,
    },
    Name(RequestNameRelated),
}

impl ReaderLoop {
    /// Keeps the last button that the switcher marked in the batch.
    pub(super) fn start_app_switcher(&mut self) {
        let mirror = self.live.service_ref().mirror();
        let switcher = &mut self.announcement.switcher;
        let mut is_new = false;
        for (event, _) in self.verification_batch.displayable() {
            let source = event.accessible_object;
            let is_unknown = is_choice(&event) && name_application(mirror, source.sender).is_none();
            if is_unknown || switcher_choice(&event, mirror).is_some() {
                switcher.choice = Destination::desde(source).map(|source| (source, Instant::now()));
                is_new = true;
            } else if event.is_gain_of_focus() {
                // The chosen window already has the focus, so its name comes with it.
                switcher
                    .choice
                    .take_if(|(chosen, _)| chosen.reference().sender != source.sender);
            }
        }
        if is_new {
            self.announcement.unsaid.leave(Scope::Switcher);
            if let Some(mut previous) = self.announcement.switcher.step.take() {
                cancel_step(self.live.service(), &mut previous);
            }
        }
    }

    // Ask the label of the last choice, or leave it for the next pass if it cannot be asked now.
    fn ask_choice(&mut self) {
        let service = self.live.service();
        let switcher = &mut self.announcement.switcher;
        let Some((button, since)) = &switcher.choice else {
            return;
        };
        let button = button.reference();
        let is_late = since.elapsed() > LONGEST_WAIT;
        let is_known = name_application(service.mirror(), button.sender).is_some();
        if is_late || is_known && !is_switcher_button(button, service.mirror()) {
            switcher.choice = None;
            return;
        }
        let mut request = RequestObjectChild::new_item();
        if is_known
            && service
                .start_object_child(&mut request, button, LABEL_PATH[0])
                .is_ok()
        {
            switcher.step = Some(Box::new(SwitcherStep::Label {
                request,
                bus: button.sender.to_owned(),
                depth: 0,
            }));
        }
    }

    /// Goes from the label to its name and says it as soon as it arrives.
    pub(super) fn advance_app_switcher(&mut self) -> Result<(), Box<dyn Error>> {
        if self.announcement.switcher.step.is_none() {
            self.ask_choice();
        }
        let Some(mut step) = self.announcement.switcher.step.take() else {
            return Ok(());
        };
        let service = self.live.service();
        match step.as_mut() {
            SwitcherStep::Label {
                request,
                bus,
                depth,
            } => match advance_label(service, request, bus, depth) {
                LabelProgress::Pending => {}
                LabelProgress::Name(name) => *step = SwitcherStep::Name(name),
                // the choice stays, and is asked again from its button
                LabelProgress::NoRoom => return Ok(()),
                LabelProgress::Unavailable => {
                    self.announcement.switcher.choice = None;
                    return Ok(());
                }
            },
            SwitcherStep::Name(request) => {
                self.announcement.switcher.choice = None;
                let mut name = TextFixed::<NAME_BYTES>::new_item();
                match service.advance_name_related(request, &mut name) {
                    Ok(RelatedNameState::InProgress) => {}
                    Ok(RelatedNameState::Completed) if !name.as_str().trim().is_empty() => {
                        let class = ClassAnnouncement::Focus;
                        return self
                            .speak_in(Scope::Switcher, name.as_str(), class)
                            .map(|_| ());
                    }
                    _ => return Ok(()),
                }
            }
        }
        self.announcement.switcher.step = Some(step);
        Ok(())
    }

    /// Forget a name that did not arrive before the focus of the chosen window.
    pub(in super::super) fn leave_app_switcher(&mut self) {
        let mirror = self.live.service_ref().mirror();
        let name = name_application(mirror, self.bus.as_str());
        // the desktop may take the focus before anybody knows its name
        let is_from_here = |(choice, _): &(Destination, Instant)| {
            name.is_none() && choice.reference().sender == self.bus.as_str()
        };
        let choice = self.announcement.switcher.choice.as_ref();
        if !is_gnome_shell(name) && !choice.is_some_and(is_from_here) {
            self.discard_app_switcher();
        }
    }

    /// Discards the request from the previous connection.
    pub(super) fn discard_app_switcher(&mut self) {
        self.announcement.switcher.choice = None;
        self.announcement.unsaid.leave(Scope::Switcher);
        if let Some(mut step) = self.announcement.switcher.step.take() {
            cancel_step(self.live.service(), &mut step);
        }
    }
}

enum LabelProgress {
    Pending,
    Name(RequestNameRelated),
    /// The question could not be sent.
    NoRoom,
    Unavailable,
}

// Follows the button's path to the text, or reports that the switcher has already changed.
fn advance_label(
    service: &mut ServiceMirror,
    request: &mut RequestObjectChild,
    bus: &str,
    depth: &mut usize,
) -> LabelProgress {
    let mut path = TextFixed::<REFERENCE_BYTES>::new_item();
    match service.advance_object_child(request, bus, &mut path) {
        Ok(ObjectChildReply::Pending) => LabelProgress::Pending,
        Ok(ObjectChildReply::Found) => {
            request_label_part(service, request, bus, path.as_str(), depth)
        }
        _ => LabelProgress::Unavailable,
    }
}

// Requests the next child or the label's name when it reaches the end.
fn request_label_part(
    service: &mut ServiceMirror,
    request: &mut RequestObjectChild,
    bus: &str,
    path: &str,
    depth: &mut usize,
) -> LabelProgress {
    if let Some(index) = LABEL_PATH.get(*depth + 1) {
        let parent = ReferenceObject {
            sender: bus,
            file_path: path,
        };
        if service.start_object_child(request, parent, *index).is_ok() {
            *depth += 1;
            return LabelProgress::Pending;
        }
        return LabelProgress::NoRoom;
    }
    let mut name = RequestNameRelated::new_item();
    if service.start_name_related(&mut name, bus, path).is_ok() {
        LabelProgress::Name(name)
    } else {
        LabelProgress::NoRoom
    }
}

// Withdraws the in-flight request of a replaced step.
fn cancel_step(service: &mut ServiceMirror, step: &mut SwitcherStep) {
    match step {
        SwitcherStep::Label { request, .. } => service.cancel_object_child(request),
        SwitcherStep::Name(request) => service.cancel_name_related(request),
    }
}

/// Recognizes the unnamed button that GNOME Shell marks when switching application.
pub(in super::super) fn switcher_choice<'a>(
    event: &AtspiEvent<'a>,
    mirror: &Mirror,
) -> Option<ReferenceObject<'a>> {
    let source = event.accessible_object;
    (is_choice(event) && is_switcher_button(source, mirror)).then_some(source)
}

// Tell whether something was chosen, in any application.
fn is_choice(event: &AtspiEvent<'_>) -> bool {
    (
        event.class_kind,
        event.value_type,
        event.detail,
        event.data1,
    ) == ("Object", "StateChanged", "selected", 1)
}

// Tell whether an object of the desktop may be a button of its switcher.
fn is_switcher_button(source: ReferenceObject<'_>, mirror: &Mirror) -> bool {
    if !is_gnome_shell(name_application(mirror, source.sender)) {
        return false;
    }
    let known = mirror
        .id_de(source.sender, source.file_path)
        .and_then(|id| mirror.accessible_object(id))
        .map(|view| view.as_domain());
    match known {
        Some(object) if object.role != Role::Unknown => {
            object.role == Role::ControlButton
                && object.object_name.is_none_or(|name| name.trim().is_empty())
        }
        _ => true,
    }
}
