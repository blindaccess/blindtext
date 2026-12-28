//! Listens to notices that appear and queues them behind the current voice.

use std::collections::VecDeque;
use std::error::Error;
use std::fmt::Write as _;

use domain::{ClassAnnouncement, Role, TextFixed, is_gnome_shell, whole_words};
use infrastructure_atspi::input_event::{AtspiEvent, ReferenceObject};
use infrastructure_atspi::mirror::table::option_flags;
use infrastructure_atspi::service::{
    AccessibleNotice, LabelApplication, RequestNotification, ServiceMirror,
};
use messages::language::SessionLanguage;
use messages::screen_reader::text_cut;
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
    waiting: WaitingNotices,
    /// How many notices have come, which gives each one its turn.
    seen: u64,
    history: history::NotificationHistory,
}

/// The notices that wait to be asked. The ones that are surely notices go before the objects of the
/// desktop that nobody knows yet, and take their place if there is no other.
#[derive(Default)]
struct WaitingNotices(VecDeque<WaitingNotice>);

struct WaitingNotice {
    source: Destination,
    notice: AccessibleNotice,
    is_sure: bool,
    turn: u64,
}

impl WaitingNotices {
    fn has(&self, source: ReferenceObject<'_>) -> bool {
        self.0
            .iter()
            .any(|waiting| waiting.source.reference() == source)
    }

    // Take the first one whose application can be asked. A busy one does not hold the others.
    fn take(&mut self, mut has_room: impl FnMut(&str) -> bool) -> Option<WaitingNotice> {
        let mut waiting = self.0.iter();
        let place = waiting.position(|notice| has_room(notice.source.reference().sender))?;
        self.0.remove(place)
    }

    // Keep a notice. Tells whether nothing was lost.
    fn keep(&mut self, notice: WaitingNotice) -> bool {
        let is_full = self.0.len() == MAXIMUM_WAITING;
        let sure = self.0.iter().take_while(|waiting| waiting.is_sure).count();
        if is_full && (!notice.is_sure || sure == self.0.len()) {
            return false;
        }
        if is_full {
            self.0.pop_back();
        }
        let place = if notice.is_sure { sure } else { self.0.len() };
        self.0.insert(place, notice);
        !is_full
    }
}

struct NotificationSlot {
    request: RequestNotification,
    text: TextFixed<CAPACITY_PHRASE_FOCUS_WITH_ANCESTORS>,
    notice: AccessibleNotice,
    turn: u64,
}

impl NotificationSlot {
    // Say at least that there is a notice, if its words did not come.
    fn tell_missing_words(&mut self, language: SessionLanguage) {
        if self.text.is_empty()
            && self.request.is_cut()
            && self.notice == AccessibleNotice::DesktopNotification
        {
            let _ = self.text.write_str(messages::notification_unread(language));
        }
    }

    // Say that there is more after a text that did not fit.
    fn mark_cut(&mut self, language: SessionLanguage) {
        if !self.text.trimmed() {
            return;
        }
        let notice = text_cut(language);
        let mut whole = self.text.as_str();
        while whole.len() + notice.len() + 2 > CAPACITY_PHRASE_FOCUS_WITH_ANCESTORS {
            let shorter = whole_words(whole);
            if shorter.len() == whole.len() {
                return;
            }
            whole = shorter;
        }
        let mut marked = TextFixed::new_item();
        let _ = write!(marked, "{whole}. {notice}");
        self.text = marked;
    }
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
            let is_sure = has_known_role(service, source);
            let is_known = notifications
                .slots
                .iter()
                .any(|slot| slot.request.matches(source))
                || notifications.waiting.has(source);
            if is_known {
                continue;
            }
            if let Some(source) = Destination::desde(source) {
                notifications.seen += 1;
                let waiting = WaitingNotice {
                    source,
                    notice,
                    is_sure,
                    turn: notifications.seen,
                };
                self.counters.rejections_queue += u32::from(!notifications.waiting.keep(waiting));
            }
        }
        self.request_waiting_notices();
    }

    // Ask the text of the notices that wait, while there is a place for another request. A desktop
    // that opens something shows many objects at once, and what the user does goes before them.
    fn request_waiting_notices(&mut self) {
        let Notifications { slots, waiting, .. } = &mut self.announcement.notifications;
        for slot in slots.iter_mut().filter(|slot| !slot.request.active_state()) {
            let service = self.live.service();
            let Some(next) = waiting.take(|bus| service.has_room_for_notices(bus)) else {
                return;
            };
            let (source, notice) = (next.source, next.notice);
            slot.text.clear();
            slot.notice = notice;
            slot.turn = next.turn;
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
            let turn = slot.turn;
            slot.tell_missing_words(self.voice.language());
            slot.mark_cut(self.voice.language());
            let text = slot.text;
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
        self.announcement.notifications.waiting.0.clear();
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

// Tell whether the mirror knows what an object is now.
fn has_known_role(service: &ServiceMirror, source: ReferenceObject<'_>) -> bool {
    let mirror = service.mirror();
    mirror
        .id_de(source.sender, source.file_path)
        .and_then(|id| mirror.accessible_object(id))
        .is_some_and(|view| !view.obsolete(option_flags::OBSOLETE_ROLE) && !view.role.is_private())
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

#[cfg(test)]
mod tests {
    use super::*;

    fn waiting(path: &str, is_sure: bool) -> WaitingNotice {
        let source = ReferenceObject {
            sender: ":1.1",
            file_path: path,
        };
        WaitingNotice {
            source: Destination::desde(source).unwrap(),
            notice: AccessibleNotice::DesktopNotification,
            is_sure,
            turn: 0,
        }
    }

    // The first notice waits for its busy application, and the one after it does not wait for it.
    #[test]
    fn a_busy_application_does_not_hold_the_others() {
        let mut notices = WaitingNotices::default();
        let mut busy = waiting("/busy", true);
        busy.source = Destination::desde(ReferenceObject {
            sender: ":1.9",
            file_path: "/busy",
        })
        .unwrap();
        for notice in [busy, waiting("/free", true)] {
            assert!(notices.keep(notice));
        }
        let taken = notices.take(|bus| bus != ":1.9").unwrap();
        assert_eq!(taken.source.reference().file_path, "/free");
        assert!(notices.take(|bus| bus != ":1.9").is_none());
        assert!(notices.take(|_| true).is_some());
    }

    // A notice that does not fit says that there is more, and never the first digits of a number.
    #[test]
    fn a_long_notice_tells_that_it_was_cut() {
        for (length, is_cut) in [(20, false), (20, true), (1020, true)] {
            let mut slot = NotificationSlot::default();
            let words = "saldo ".repeat(length / 6);
            write!(slot.text, "{words}123456").unwrap();
            if is_cut {
                slot.text.note_missing();
            }
            let whole = slot.text;
            slot.mark_cut(SessionLanguage::Spanish);
            assert_eq!(slot.text == whole, !is_cut);
            let said = slot.text.as_str();
            assert_eq!(said.ends_with(". Hay más texto."), is_cut);
            let fits = length < 1000;
            assert!(!fits || said.contains("123456"), "{said}");
            assert!(fits || said.ends_with("saldo. Hay más texto."), "{said}");
        }
    }

    // A desktop shows many unknown objects at once, and the only real notice comes the last.
    #[test]
    fn a_sure_notice_always_has_a_place() {
        let mut notices = WaitingNotices::default();
        for index in 0..MAXIMUM_WAITING {
            assert!(notices.keep(waiting(&format!("/{index}"), false)));
        }
        assert!(!notices.keep(waiting("/unknown", false)));
        for path in ["/first", "/second"] {
            assert!(!notices.keep(waiting(path, true)));
        }
        let paths: Vec<_> = notices.0.iter().map(|notice| notice.source).collect();
        let paths: Vec<_> = paths
            .iter()
            .map(|path| path.reference().file_path)
            .collect();
        assert_eq!(paths[..3], ["/first", "/second", "/0"]);
        assert_eq!(paths.len(), MAXIMUM_WAITING);
        // among sure ones the first that came stay
        for index in 0..MAXIMUM_WAITING {
            notices.keep(waiting(&format!("/sure{index}"), true));
        }
        assert!(notices.0.iter().all(|notice| notice.is_sure));
        assert!(notices.has(waiting("/first", true).source.reference()));
    }
}
