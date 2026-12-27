//! Ask again for a focused object left unknown by lost events or a busy application.

use std::error::Error;
use std::time::{Duration, Instant};

use domain::{ClassAnnouncement, Role};
use infrastructure_atspi::batch_events::lost_events_of;
use infrastructure_atspi::mirror::{ViewObject, table::option_flags};
use infrastructure_atspi::service::{BatchFocus, StateBatchFocus};
use messages::command_notice::CommandNotice;

use super::ReaderLoop;
use super::batch::{object_of_mirror, web_metadata};
use super::source_items::{NoticeText, unsaid::Scope};

const RETRY_DELAY: Duration = Duration::from_millis(250);
// Each query waits for seconds, so this insists for about two minutes.
const MAXIMUM_RETRIES: u8 = 24;
// An application that answers at once that it cannot say what has the focus is asked for a second.
const MAXIMUM_REFUSALS: u8 = 4;

// Distinguish a query in flight from one waiting for a busy provider.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Recheck {
    Idle,
    Waiting(Instant),
    Asking,
}

// Keep one query for the object that already has the focus.
pub(super) struct FocusRecheck {
    request: Box<BatchFocus>,
    state: Recheck,
    attempts: u8,
    unannounced: bool,
    /// The object still has the focus, and only its data was lost.
    after_loss: bool,
    /// The focus was said without its attributes, which had not come.
    without_attributes: bool,
    /// The last key at that time. A later one leaves them out.
    last_key: Option<u32>,
}

impl FocusRecheck {
    // Start without a query.
    pub(super) fn new() -> Self {
        Self {
            request: Box::new(BatchFocus::new_item()),
            state: Recheck::Idle,
            attempts: 0,
            unannounced: false,
            after_loss: false,
            without_attributes: false,
            last_key: None,
        }
    }

    // Schedule the next query while attempts remain.
    fn retry(&mut self, delay: Duration, maximum: u8) {
        self.state = if self.attempts < maximum {
            Recheck::Waiting(Instant::now() + delay)
        } else {
            Recheck::Idle
        };
        self.attempts = self.attempts.saturating_add(1);
    }
}

impl ReaderLoop {
    // Schedule the query when the lost events may include those of the focus.
    pub(super) fn note_lost_events(&mut self) {
        if !self.bus.trimmed() && lost_events_of(&self.verification_batch, self.bus.as_str()) {
            // A focus that nobody said yet has to be said when the answer comes.
            let unannounced = self.announcement.rescue_focus.recheck.unannounced;
            self.discard_focus_recheck();
            let recheck = &mut self.announcement.rescue_focus.recheck;
            recheck.state = Recheck::Waiting(Instant::now());
            recheck.unannounced = unannounced;
            recheck.after_loss = true;
            // The return to a window may be among the lost events.
            if self.announcement.unavailable.take().is_some() {
                self.olvidar_announcement();
            }
        }
    }

    // Insist on a focus whose application did not answer in time.
    pub(super) fn note_unanswered_focus(&mut self, announced: bool) {
        let lacks_attributes = announced
            && self
                .focused_view()
                .is_some_and(|view| view.obsolete(option_flags::OBSOLETE_ATTRIBUTES));
        let last_key = self.origin_state.last_key().map(|key| key.cause);
        let recheck = &mut self.announcement.rescue_focus.recheck;
        recheck.unannounced |= !announced;
        if lacks_attributes {
            (recheck.without_attributes, recheck.last_key) = (true, last_key);
        }
        if recheck.state == Recheck::Idle {
            recheck.retry(Duration::ZERO, MAXIMUM_RETRIES);
        }
    }

    // Tell whether the object that has the focus is not even in the mirror.
    pub(super) fn focus_has_no_card(&self) -> bool {
        self.focused_view().is_none()
    }

    // Tell whether nothing can be said of the object that has the focus.
    pub(super) fn focus_is_unknown(&self) -> bool {
        self.focused_view().is_none_or(|view| is_blank(&view))
    }

    // The object that has the focus, if the mirror knows it.
    fn focused_view(&self) -> Option<ViewObject<'_>> {
        let mirror = self.live.service_ref().mirror();
        mirror.accessible_object(mirror.id_de(self.bus.as_str(), self.file_path.as_str())?)
    }

    // Complete the focus in the mirror and announce it if it is still unspoken.
    pub(super) fn advance_focus_recheck(&mut self) -> Result<(), Box<dyn Error>> {
        if !self.query_focus_again() {
            return Ok(());
        }
        if !self.announcement.rescue_focus.recheck.unannounced {
            return self.say_late_attributes();
        }
        self.announcement.rescue_focus.recheck.without_attributes = false;
        let service = self.live.service_ref();
        let object = object_of_mirror(service, self.bus.as_str(), self.file_path.as_str());
        if object.is_none() || self.focus_is_unknown() {
            return self.explain_unknown_focus();
        }
        self.announcement.rescue_focus.recheck.unannounced = false;
        let time = self.indicator.now_ns();
        self.speak(time, time, None)
    }

    // Add what a page tells of the focus, which came after the rest of it was said.
    fn say_late_attributes(&mut self) -> Result<(), Box<dyn Error>> {
        if !self.announcement.rescue_focus.recheck.without_attributes {
            return Ok(());
        }
        let Some(view) = self
            .focused_view()
            .filter(|view| !view.obsolete(option_flags::OBSOLETE_ATTRIBUTES))
        else {
            return Ok(());
        };
        let mut text = NoticeText::new_item();
        let mirror = self.live.service_ref().mirror();
        web_metadata::append(&mut text, mirror, view.id, self.voice.language());
        let recheck = &mut self.announcement.rescue_focus.recheck;
        recheck.without_attributes = false;
        let last_key = self.origin_state.last_key().map(|key| key.cause);
        if text.is_empty() || recheck.last_key != last_key {
            return Ok(());
        }
        let scope = Scope::of_application(self.bus.as_str());
        self.speak_in(scope, text.as_str(), ClassAnnouncement::AnnouncementPolite)
            .map(|_| ())
    }

    // Say that the focus cannot be read, once nobody insists any more. An application that has gone
    // leaves no focus.
    fn explain_unknown_focus(&mut self) -> Result<(), Box<dyn Error>> {
        if self.focus_is_being_asked() || !self.focus_is_unknown() {
            return Ok(());
        }
        self.announcement.rescue_focus.recheck.unannounced = false;
        let mirror = self.live.service_ref().mirror();
        if mirror.application_layer(self.bus.as_str()).is_none() {
            return Ok(());
        }
        let notice = CommandNotice::UnknownFocus.text(self.voice.language());
        self.journal.note(0, notice);
        self.queue_notice(notice)
    }

    // Move the query forward and tell whether one has just ended.
    fn query_focus_again(&mut self) -> bool {
        let recheck = &mut self.announcement.rescue_focus.recheck;
        let is_waiting = recheck.unannounced;
        let service = self.live.service();
        let reply = match recheck.state {
            Recheck::Idle => return false,
            Recheck::Waiting(time) if Instant::now() < time => return false,
            Recheck::Waiting(_) => {
                let (bus, path) = (self.bus.as_str(), self.file_path.as_str());
                service.send_patient_focus(&mut recheck.request, bus, path)
            }
            Recheck::Asking => service.advance_batch_focus(&mut recheck.request),
        };
        match reply {
            Ok(StateBatchFocus::InProgress) => {
                recheck.state = Recheck::Asking;
                return false;
            }
            Ok(StateBatchFocus::Completed(outcome)) if outcome.deadline_elapsed => {
                recheck.retry(RETRY_DELAY, MAXIMUM_RETRIES);
            }
            Ok(StateBatchFocus::Completed(_)) | Err(_) => {
                recheck.state = Recheck::Idle;
                if is_waiting && self.focus_is_unknown() {
                    let recheck = &mut self.announcement.rescue_focus.recheck;
                    recheck.retry(RETRY_DELAY, MAXIMUM_REFUSALS);
                }
            }
        }
        true
    }

    // Tell whether the data of the focus is still on its way.
    pub(super) fn focus_is_being_asked(&self) -> bool {
        self.announcement.rescue_focus.recheck.state != Recheck::Idle
    }

    // Tell whether the focus is the same and only waits for the data that a loss took away.
    pub(super) fn focus_is_being_confirmed(&self) -> bool {
        self.focus_is_being_asked() && self.announcement.rescue_focus.recheck.after_loss
    }

    // Drop the query when another object takes the focus.
    pub(super) fn discard_focus_recheck(&mut self) {
        let recheck = &mut self.announcement.rescue_focus.recheck;
        if recheck.state == Recheck::Asking {
            self.live.service().cancel_batch_focus(&mut recheck.request);
        }
        recheck.state = Recheck::Idle;
        recheck.attempts = 0;
        recheck.unannounced = false;
        recheck.after_loss = false;
        recheck.without_attributes = false;
    }
}

// Tell whether an object came without what it is and what it is called.
fn is_blank(view: &ViewObject<'_>) -> bool {
    let is_empty = |text: Option<&str>| text.is_none_or(|text| text.trim().is_empty());
    view.role == Role::Invalid && is_empty(view.object_name) && is_empty(view.details)
}

#[cfg(test)]
mod tests {
    use super::super::test_events::mirror_with;
    use super::*;

    // A complete answer without a role or a name says as little as no answer.
    #[test]
    fn an_object_without_role_or_name_is_blank() {
        for (name, role, expected) in [
            ("", Role::Invalid, true),
            ("Accept", Role::Invalid, false),
            ("", Role::ControlButton, false),
        ] {
            let mirror = mirror_with(":1.7", "/object", name, role);
            let view = mirror
                .accessible_object(mirror.id_de(":1.7", "/object").unwrap())
                .unwrap();
            assert_eq!(is_blank(&view), expected, "{name} {role:?}");
        }
    }

    // A busy application is asked several times, but not forever.
    #[test]
    fn retries_end() {
        let mut recheck = FocusRecheck::new();
        for _ in 0..MAXIMUM_RETRIES {
            recheck.retry(RETRY_DELAY, MAXIMUM_RETRIES);
            assert!(matches!(recheck.state, Recheck::Waiting(_)));
        }
        recheck.retry(RETRY_DELAY, MAXIMUM_RETRIES);
        assert!(recheck.state == Recheck::Idle);
        // one that refuses ends sooner
        let mut recheck = FocusRecheck::new();
        while recheck.attempts < MAXIMUM_REFUSALS {
            recheck.retry(RETRY_DELAY, MAXIMUM_REFUSALS);
        }
        recheck.retry(RETRY_DELAY, MAXIMUM_REFUSALS);
        assert!(recheck.state == Recheck::Idle);
    }
}
