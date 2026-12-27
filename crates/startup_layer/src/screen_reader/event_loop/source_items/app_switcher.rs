//! Says the application that GNOME Shell's switcher chooses with Alt+Tab.

use std::error::Error;

use domain::{ClassAnnouncement, Role, TextFixed, is_gnome_shell};
use infrastructure_atspi::input_event::{AtspiEvent, ReferenceObject};
use infrastructure_atspi::mirror::Mirror;
use infrastructure_atspi::service::{
    ObjectChildReply, RelatedNameState, RequestNameRelated, RequestObjectChild, ServiceMirror,
};

use super::super::{ReaderLoop, overview::name_application};

const REFERENCE_BYTES: usize = 256;
const NAME_BYTES: usize = 256;
// The switcher button keeps a panel with the icon first and the name label after.
const LABEL_PATH: [i32; 2] = [0, 1];

#[derive(Default)]
pub(in super::super) struct AppSwitcher {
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
    /// Requests the label of the last button the switcher marked in the batch.
    pub(super) fn start_app_switcher(&mut self) {
        let service = self.live.service();
        let mut chosen = None;
        for (event, _) in self.verification_batch.displayable() {
            if let Some(source) = switcher_choice(&event, service.mirror()) {
                chosen = Some((source.sender.to_owned(), source.file_path.to_owned()));
            } else if event.is_gain_of_focus() {
                // The chosen window already has the focus, so its name comes with it.
                chosen.take_if(|(bus, _)| bus != event.accessible_object.sender);
            }
        }
        let Some((bus, path)) = chosen else {
            return;
        };
        if let Some(mut previous) = self.announcement.switcher.step.take() {
            cancel_step(service, &mut previous);
        }
        let mut request = RequestObjectChild::new_item();
        let button = ReferenceObject {
            sender: &bus,
            file_path: &path,
        };
        if service
            .start_object_child(&mut request, button, LABEL_PATH[0])
            .is_ok()
        {
            self.announcement.switcher.step = Some(Box::new(SwitcherStep::Label {
                request,
                bus,
                depth: 0,
            }));
        }
    }

    /// Goes from the label to its name and says it as soon as it arrives.
    pub(super) fn advance_app_switcher(&mut self) -> Result<(), Box<dyn Error>> {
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
                LabelProgress::Unavailable => return Ok(()),
            },
            SwitcherStep::Name(request) => {
                let mut name = TextFixed::<NAME_BYTES>::new_item();
                match service.advance_name_related(request, &mut name) {
                    Ok(RelatedNameState::InProgress) => {}
                    Ok(RelatedNameState::Completed) if !name.as_str().trim().is_empty() => {
                        return self.speak_announcement(name.as_str(), ClassAnnouncement::Focus);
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
        if !is_gnome_shell(name_application(mirror, self.bus.as_str())) {
            self.discard_app_switcher();
        }
    }

    /// Discards the request from the previous connection.
    pub(super) fn discard_app_switcher(&mut self) {
        if let Some(mut step) = self.announcement.switcher.step.take() {
            cancel_step(self.live.service(), &mut step);
        }
    }
}

enum LabelProgress {
    Pending,
    Name(RequestNameRelated),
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
        return LabelProgress::Unavailable;
    }
    let mut name = RequestNameRelated::new_item();
    if service.start_name_related(&mut name, bus, path).is_ok() {
        LabelProgress::Name(name)
    } else {
        LabelProgress::Unavailable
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
    if (
        event.class_kind,
        event.value_type,
        event.detail,
        event.data1,
    ) != ("Object", "StateChanged", "selected", 1)
    {
        return None;
    }
    let source = event.accessible_object;
    if !is_gnome_shell(name_application(mirror, source.sender)) {
        return None;
    }
    let known = mirror
        .id_de(source.sender, source.file_path)
        .and_then(|id| mirror.accessible_object(id))
        .map(|view| view.as_domain());
    match known {
        Some(object) if object.role != Role::Unknown => (object.role == Role::ControlButton
            && object.object_name.is_none_or(|name| name.trim().is_empty()))
        .then_some(source),
        _ => Some(source),
    }
}
