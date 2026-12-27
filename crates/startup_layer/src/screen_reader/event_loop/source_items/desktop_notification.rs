//! Listens to notices that appear and queues them behind the current voice.

use std::collections::VecDeque;
use std::error::Error;

use domain::{ClassAnnouncement, Role, TextFixed, is_gnome_shell};
use infrastructure_atspi::input_event::{AtspiEvent, ReferenceObject};
use infrastructure_atspi::mirror::table::option_flags;
use infrastructure_atspi::service::{
    AccessibleNotice, LabelApplication, RequestNotification, ServiceMirror,
};
use messages::speak_focus::CAPACITY_PHRASE_FOCUS_WITH_ANCESTORS;

use super::super::{ReaderLoop, overview::name_application, relations::Destination};
use super::unsaid::Scope;

mod history;

const MAXIMUM_REQUESTS: usize = 4;
/// Notices that wait for a request, when several come at once.
const MAXIMUM_WAITING: usize = 16;

#[derive(Default)]
pub(in super::super) struct Notifications {
    slots: [NotificationSlot; MAXIMUM_REQUESTS],
    waiting: VecDeque<(Destination, AccessibleNotice)>,
    /// How many requests have been sent, which gives each notice its turn.
    asked: u64,
    history: history::NotificationHistory,
}

struct NotificationSlot {
    request: RequestNotification,
    text: TextFixed<CAPACITY_PHRASE_FOCUS_WITH_ANCESTORS>,
    notice: AccessibleNotice,
    turn: u64,
}

impl Default for NotificationSlot {
    // Reserves the buffers before receiving events.
    fn default() -> Self {
        Self {
            request: RequestNotification::new_item(),
            text: TextFixed::new_item(),
            notice: AccessibleNotice::default(),
            turn: 0,
        }
    }
}

impl ReaderLoop {
    /// Read new desktop notifications and notices in the focused app.
    pub(super) fn start_notifications(&mut self) {
        let notifications = &mut self.announcement.notifications;
        let service = self.live.service();
        for (event, _) in self.verification_batch.displayable() {
            let Some(notice) = notice_kind(&event, service, self.bus.as_str()) else {
                continue;
            };
            let source = event.accessible_object;
            let is_known = notifications
                .slots
                .iter()
                .any(|slot| slot.request.matches(source))
                || notifications
                    .waiting
                    .iter()
                    .any(|(waiting, _)| waiting.reference() == source);
            if is_known {
                continue;
            }
            if notifications.waiting.len() == MAXIMUM_WAITING {
                self.counters.rejections_queue += 1;
                break;
            }
            if let Some(source) = Destination::desde(source) {
                notifications.waiting.push_back((source, notice));
            }
        }
        self.request_waiting_notices();
    }

    // Ask the text of the notices that wait, while there is a place for another request. A desktop
    // that opens something shows many objects at once, and what the user does goes before them.
    fn request_waiting_notices(&mut self) {
        let Notifications {
            slots,
            waiting,
            asked,
            ..
        } = &mut self.announcement.notifications;
        for slot in slots.iter_mut().filter(|slot| !slot.request.active_state()) {
            let service = self.live.service_ref();
            let Some((source, notice)) = waiting.pop_front_if(|(source, _)| {
                service.has_room_for_notices(source.reference().sender)
            }) else {
                return;
            };
            slot.text.clear();
            slot.notice = notice;
            *asked += 1;
            slot.turn = *asked;
            let _ = self.live.service().start_notification(
                &mut slot.request,
                source.reference(),
                notice,
            );
        }
    }

    /// Queues notifications whose text has already arrived.
    pub(super) fn advance_notifications(&mut self) -> Result<(), Box<dyn Error>> {
        for index in 0..MAXIMUM_REQUESTS {
            let slot = &mut self.announcement.notifications.slots[index];
            if !slot.request.active_state() {
                continue;
            }
            let service = self.live.service();
            match service.advance_notification(&mut slot.request, &mut slot.text) {
                Ok(false) => continue,
                Err(_) => service.cancel_notification(&mut slot.request),
                Ok(true) => {}
            }
            let (text, turn) = (slot.text, slot.turn);
            let is_global = matches!(
                slot.notice,
                AccessibleNotice::DesktopNotification | AccessibleNotice::LegacyNotification
            );
            // What an application shows is not for the one where the user is now.
            if text.is_empty() || !is_global && !slot.request.is_from(self.bus.as_str()) {
                continue;
            }
            self.tell_notice(is_global.then_some(turn), &text)?;
        }
        self.request_waiting_notices();
        Ok(())
    }

    // Say a notice of the desktop anywhere. The bar of an application is not said in another one, not
    // even if it had to wait.
    fn tell_notice(
        &mut self,
        global_turn: Option<u64>,
        text: &TextFixed<CAPACITY_PHRASE_FOCUS_WITH_ANCESTORS>,
    ) -> Result<(), Box<dyn Error>> {
        let (scope, class) = if let Some(turn) = global_turn {
            let history = &mut self.announcement.notifications.history;
            history.remember(text, turn);
            (Scope::Anywhere, ClassAnnouncement::Notification)
        } else {
            let scope = Scope::of_application(self.bus.as_str());
            (scope, ClassAnnouncement::AnnouncementPolite)
        };
        self.speak_in(scope, text.as_str(), class)?;
        Ok(())
    }

    /// Discards requests from the previous connection.
    pub(super) fn discard_notifications(&mut self) {
        self.announcement.notifications.waiting.clear();
        let service = self.live.service();
        for slot in &mut self.announcement.notifications.slots {
            service.cancel_notification(&mut slot.request);
        }
    }
}

/// Choose a notice from the desktop or the focused GTK application.
fn notice_kind(
    event: &AtspiEvent<'_>,
    service: &ServiceMirror,
    focused_bus: &str,
) -> Option<AccessibleNotice> {
    let source = event.accessible_object;
    let mirror = service.mirror();
    if (event.class_kind, event.value_type) == ("Window", "Create") {
        return (name_application(mirror, source.sender) == Some("notification-daemon"))
            .then_some(AccessibleNotice::LegacyNotification);
    }
    if (
        event.class_kind,
        event.value_type,
        event.detail,
        event.data1,
    ) != ("Object", "StateChanged", "showing", 1)
    {
        return None;
    }
    notice_of_object(source, service, focused_bus)
}

// Choose a notice by what the mirror knows of the object that appeared.
fn notice_of_object(
    source: ReferenceObject<'_>,
    service: &ServiceMirror,
    focused_bus: &str,
) -> Option<AccessibleNotice> {
    let mirror = service.mirror();
    let shell = is_gnome_shell(name_application(mirror, source.sender))
        .then_some(AccessibleNotice::DesktopNotification);
    let object = mirror
        .id_de(source.sender, source.file_path)
        .and_then(|id| mirror.accessible_object(id));
    match object {
        Some(view) if view.defunct() => None,
        // the role from before says nothing, and this one is asked
        Some(view) if shell.is_some() && view.obsolete(option_flags::OBSOLETE_ROLE) => shell,
        Some(view) if !has_notice_parent(service, view) => None,
        Some(view) if view.role != Role::Unknown => {
            notice_of_role(view.role, service, source.sender, focused_bus)
        }
        _ => shell,
    }
}

/// Leave top-level alerts and panels to the normal focus path.
fn has_notice_parent(
    service: &ServiceMirror,
    view: infrastructure_atspi::mirror::ViewObject<'_>,
) -> bool {
    !matches!(view.role, Role::Alert | Role::Panel)
        || view
            .parent_node
            .and_then(|parent| service.mirror().accessible_object(parent))
            .is_some_and(|parent| parent.role != Role::ApplicationInstance)
}

/// Select the supported notice role from the desktop or focused GTK provider.
fn notice_of_role(
    role: Role,
    service: &ServiceMirror,
    sender: &str,
    focused_bus: &str,
) -> Option<AccessibleNotice> {
    let notice = match role {
        Role::Notification => return Some(AccessibleNotice::DesktopNotification),
        Role::BarOfInformation => AccessibleNotice::InformationBar,
        Role::Alert => AccessibleNotice::Alert,
        Role::Panel => AccessibleNotice::Popup,
        _ => return None,
    };
    (sender == focused_bus
        && service
            .label_of(sender)
            .as_ref()
            .is_some_and(LabelApplication::is_gtk))
    .then_some(notice)
}
