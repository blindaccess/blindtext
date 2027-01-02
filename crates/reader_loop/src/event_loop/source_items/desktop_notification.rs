//! Listens to notices that appear and queues them behind the current voice.

use crate::LoopError;
use std::fmt::Write as _;
use std::time::Instant;

use crate::applications::AppQueries;
use crate::applications::RequestNotification;
use accessible_mirror::{Mirror, option_flags};
use domain::{
    AccessibleEvent, ClassAnnouncement, Happening, ObjectAddress, ObjectId, ReferenceObject, Role,
    State, TextFixed, WindowChange, is_gnome_shell, say_if_cut,
};
use messages::language::SessionLanguage;
use messages::screen_reader::sentence_cut;
use messages::speak_focus::CAPACITY_PHRASE_FOCUS_WITH_ANCESTORS;

use super::super::ReaderLoop;
use application_layer::{
    chosen_item::is_in_another_window,
    desktop_notices::{NotificationHistory, WaitingNotices},
    known_objects::shell::name_application,
    queries::{
        AccessibleNotice, Applications, AskedNotice, EventBatch, LabelApplication, NoticeQueries,
    },
    waiting_speech::Scope,
};

mod history;

const MAXIMUM_REQUESTS: usize = 4;

#[derive(Default)]
pub(in super::super) struct Notifications {
    slots: [NotificationSlot; MAXIMUM_REQUESTS],
    waiting: WaitingNotices<AccessibleNotice>,
    history: NotificationHistory,
}

struct NotificationSlot {
    request: RequestNotification,
    text: TextFixed<CAPACITY_PHRASE_FOCUS_WITH_ANCESTORS>,
    notice: AccessibleNotice,
    turn: u64,
    /// The object that shows the notice.
    source: Option<ObjectAddress>,
}

impl Notifications {
    // When a notice whose question was refused is asked again.
    pub(in super::super) fn deadline(&self) -> Option<Instant> {
        self.waiting.deadline()
    }
}

impl NotificationSlot {
    // Tell whether an application shows it where the user is not now.
    fn is_shown_elsewhere(&self, mirror: &Mirror, focus: (&str, &str)) -> bool {
        let source = self.source.as_ref().map(ObjectAddress::as_reference);
        !self.request.is_from(focus.0)
            || source.is_some_and(|source| {
                is_in_another_window(mirror, focus, (source.sender, source.path))
            })
    }

    // Tell whether the notice is of the desktop, and not of the application in front.
    const fn is_global(&self) -> bool {
        matches!(
            self.notice,
            AccessibleNotice::DesktopNotification | AccessibleNotice::LegacyNotification
        )
    }

    // Say what is missing: that there is a notice, if none of its words came, or that it has more of them.
    fn tell_missing_words(&mut self, language: SessionLanguage, is_cut: bool) {
        if self.text.is_empty() {
            if is_cut && self.is_global() {
                let _ = self.text.write_str(messages::notification_unread(language));
            }
            return;
        }
        if is_cut {
            self.text.note_missing();
        }
        say_if_cut(&mut self.text, sentence_cut(language));
    }
}

impl Default for NotificationSlot {
    // Reserves the buffers before receiving events.
    fn default() -> Self {
        Self {
            request: RequestNotification::default(),
            text: TextFixed::new(),
            notice: AccessibleNotice::default(),
            turn: 0,
            source: None,
        }
    }
}

impl ReaderLoop {
    /// Read new desktop notifications and notices in the focused app.
    pub(super) fn start_notifications(&mut self) -> Result<(), LoopError> {
        let notifications = &mut self.announcement.notifications;
        let service = self.desk.live.service();
        for (event, _) in self.events.told() {
            let Some(notice) = notice_kind(&event, service, self.desk.bus.as_str()) else {
                continue;
            };
            let source = event.source;
            let is_sure = has_known_role(service, source);
            let is_known = notifications
                .slots
                .iter()
                .any(|slot| slot.request.matches(source))
                || notifications.waiting.has(source);
            if is_known {
                continue;
            }
            if let Some(source) = ObjectAddress::from_reference(source) {
                let is_kept = notifications.waiting.keep(source, notice, is_sure);
                self.counters.rejections_queue += u32::from(!is_kept);
            }
        }
        self.request_waiting_notices()
    }

    // Ask the text of the notices that wait, while there is a place for another request. A desktop
    // that opens something shows many objects at once, and what the user does goes before them.
    fn request_waiting_notices(&mut self) -> Result<(), LoopError> {
        for index in 0..MAXIMUM_REQUESTS {
            let Notifications { slots, waiting, .. } = &mut self.announcement.notifications;
            let slot = &mut slots[index];
            if slot.request.active_state() {
                continue;
            }
            let now = Instant::now();
            let service = self.desk.live.service();
            let Some(next) = waiting.take(now, |bus| service.has_room_for_notices(bus)) else {
                return Ok(());
            };
            let (source, notice) = (next.source, next.kind);
            slot.text.clear();
            slot.notice = notice;
            slot.turn = next.turn;
            slot.source = Some(source);
            let sent = service.start_notification(&mut slot.request, source.as_reference(), notice);
            if sent.is_err() && !waiting.give_back(next, now) && next.is_sure && slot.is_global() {
                // nobody will read it any more, and the user has to know that there was one
                let mut text = TextFixed::new();
                let _ = text.write_str(messages::notification_unread(self.desk.language));
                self.tell_notice(Some(next.turn), None, &text)?;
            }
        }
        Ok(())
    }

    /// Queues notifications whose text has already arrived.
    pub(super) fn advance_notifications(&mut self) -> Result<(), LoopError> {
        for index in 0..MAXIMUM_REQUESTS {
            let slot = &mut self.announcement.notifications.slots[index];
            if !slot.request.active_state() {
                continue;
            }
            let service = self.desk.live.service();
            match service.advance_notification(&mut slot.request, &mut slot.text) {
                Ok(false) => continue,
                Err(_) => service.cancel_notification(&mut slot.request),
                Ok(true) => {}
            }
            let turn = slot.turn;
            let is_cut = slot.request.is_cut();
            slot.tell_missing_words(self.desk.language, is_cut);
            let text = slot.text;
            let is_global = slot.is_global();
            // What an application shows is not for another one, nor for another window of its own.
            let mirror = self.desk.live.service_ref().mirror();
            let focus = (self.desk.bus.as_str(), self.desk.path.as_str());
            if text.is_empty() || !is_global && slot.is_shown_elsewhere(mirror, focus) {
                continue;
            }
            let source = slot.source.as_ref().map(ObjectAddress::as_reference);
            let shown = source.and_then(|source| mirror.id_of(source.sender, source.path));
            self.tell_notice(is_global.then_some(turn), shown, &text)?;
        }
        self.request_waiting_notices()
    }

    // Say a notice of the desktop anywhere. The bar of an application is not said in another one, not
    // even if it had to wait.
    fn tell_notice(
        &mut self,
        global_turn: Option<u64>,
        shown: Option<ObjectId>,
        text: &TextFixed<CAPACITY_PHRASE_FOCUS_WITH_ANCESTORS>,
    ) -> Result<(), LoopError> {
        let (scope, class) = if let Some(turn) = global_turn {
            let history = &mut self.announcement.notifications.history;
            history.remember(text, turn);
            (Scope::Anywhere, ClassAnnouncement::Notification)
        } else {
            let application = Scope::of_application(self.desk.bus.as_str());
            let scope = shown.map_or(application, Scope::Shown);
            (scope, ClassAnnouncement::AnnouncementPolite)
        };
        self.speak_in(scope, text.as_str(), class)?;
        Ok(())
    }

    /// Discards requests from the previous connection.
    pub(super) fn discard_notifications(&mut self) {
        self.announcement.notifications.waiting.clear();
        let service = self.desk.live.service();
        for slot in &mut self.announcement.notifications.slots {
            service.cancel_notification(&mut slot.request);
        }
    }
}

/// Choose a notice from the desktop or the focused GTK application.
fn notice_kind(
    event: &AccessibleEvent<'_>,
    service: &AppQueries,
    focused_bus: &str,
) -> Option<AccessibleNotice> {
    let source = event.source;
    let mirror = service.mirror();
    if matches!(event.what, Happening::Window(WindowChange::Created, _)) {
        return (name_application(mirror, source.sender) == Some("notification-daemon"))
            .then_some(AccessibleNotice::LegacyNotification);
    }
    if !event.turns(State::VisibleInScreen, true) {
        return None;
    }
    notice_of_object(source, service, focused_bus)
}

// Choose a notice by what the mirror knows of the object that appeared.
fn notice_of_object(
    source: ReferenceObject<'_>,
    service: &AppQueries,
    focused_bus: &str,
) -> Option<AccessibleNotice> {
    let mirror = service.mirror();
    let shell = is_gnome_shell(name_application(mirror, source.sender))
        .then_some(AccessibleNotice::DesktopNotification);
    let object = mirror
        .id_of(source.sender, source.path)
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
fn has_known_role(service: &AppQueries, source: ReferenceObject<'_>) -> bool {
    let mirror = service.mirror();
    mirror
        .id_of(source.sender, source.path)
        .and_then(|id| mirror.accessible_object(id))
        .is_some_and(|view| !view.obsolete(option_flags::OBSOLETE_ROLE) && !view.role.is_private())
}

/// Leave top-level alerts and panels to the normal focus path.
fn has_notice_parent(service: &AppQueries, view: accessible_mirror::ViewObject<'_>) -> bool {
    !matches!(view.role, Role::Alert | Role::Panel)
        || view
            .parent_node
            .and_then(|parent| service.mirror().accessible_object(parent))
            .is_some_and(|parent| parent.role != Role::ApplicationInstance)
}

/// Select the supported notice role from the desktop or focused GTK provider.
fn notice_of_role(
    role: Role,
    service: &AppQueries,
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

    // Both kinds of notice of the desktop are told although their words did not come.
    #[test]
    fn a_notice_without_words_is_told_if_it_is_of_the_desktop() {
        for (notice, is_told) in [
            (AccessibleNotice::DesktopNotification, true),
            (AccessibleNotice::LegacyNotification, true),
            (AccessibleNotice::Popup, false),
        ] {
            for is_cut in [true, false] {
                let mut slot = NotificationSlot {
                    notice,
                    ..NotificationSlot::default()
                };
                slot.tell_missing_words(SessionLanguage::Spanish, is_cut);
                assert_eq!(!slot.text.is_empty(), is_told && is_cut, "{notice:?}");
            }
        }
    }

    // A notice that does not fit says that there is more, and never the first digits of a number.
    #[test]
    fn a_long_notice_tells_that_it_was_cut() {
        for (length, is_cut) in [(20, false), (20, true), (1020, true)] {
            let mut slot = NotificationSlot::default();
            let words = "saldo ".repeat(length / 6);
            write!(slot.text, "{words}123456").unwrap();
            let whole = slot.text;
            slot.tell_missing_words(SessionLanguage::Spanish, is_cut);
            assert_eq!(slot.text == whole, !is_cut);
            let said = slot.text.as_str();
            assert_eq!(said.ends_with(". Hay más texto."), is_cut);
            let fits = length < 1000;
            assert!(!fits || said.contains("123456"), "{said}");
            assert!(fits || said.ends_with("saldo. Hay más texto."), "{said}");
        }
    }
}
