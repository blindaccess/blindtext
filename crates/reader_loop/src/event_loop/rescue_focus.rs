//! Recovery of the last focus when its reserve in the AT-SPI channel runs out.

use crate::LoopError;
use std::fmt::Write as _;
use std::time::{Duration, Instant};

use crate::applications::AppQueries;
use crate::applications::RequestFocusRescued;
use accessible_mirror::Mirror;
use application_layer::{
    focus_confirmation::{ConfirmationTurn, FocusConfirmation, FocusMoment},
    known_objects::shell::name_application,
    queries::{EventBatch, FocusConfirmationQueries, StateFocusRescued},
    waiting_speech::Scope,
};
use domain::{ObjectAddress, ReferenceObject, State, is_gnome_shell, object_current};
use messages::command_notice::CommandNotice;

use super::{ReaderLoop, descendant::DescendantActive, focus_recheck::FocusRecheck};

/// What the start of the reader waits for one answer. A slow one comes later to the loop.
const PATIENCE_AT_START: Duration = Duration::from_millis(250);

/// The question for a focus that has to be confirmed, and what decides when to ask it.
pub(super) struct RescueFocus {
    request: RequestFocusRescued,
    confirmation: FocusConfirmation,
    pub(super) recheck: FocusRecheck,
    /// The candidate comes from what the mirror had at the start, so another one may be the real one.
    is_guess: bool,
}

impl RescueFocus {
    pub(super) fn new() -> Self {
        Self {
            request: RequestFocusRescued::default(),
            confirmation: FocusConfirmation::default(),
            recheck: FocusRecheck::new(),
            is_guess: false,
        }
    }

    pub(super) fn in_progress(&self) -> bool {
        self.confirmation.candidate().is_some()
    }

    // Take an object to confirm before making it the reader's focus, and ask for its state.
    fn confirm(
        &mut self,
        service: &mut AppQueries,
        object: ReferenceObject<'_>,
        moment: FocusMoment,
    ) {
        service.cancel_focus_rescued(&mut self.request);
        self.is_guess = false;
        self.confirmation.begin(object, moment, Instant::now());
        self.ask(service);
    }

    // Ask for the state of the object, or leave it for a bit later if there is no room.
    fn ask(&mut self, service: &mut AppQueries) {
        let Some((object, _)) = self.confirmation.candidate() else {
            return;
        };
        let sent = service.start_focus_rescued(&mut self.request, object.as_reference());
        if sent.is_ok() {
            self.confirmation.note_sent();
        } else {
            self.confirmation.ask_later(Instant::now());
        }
    }
}

// Give a focused control priority over GNOME's background stage.
fn startup_focus(mirror: &Mirror) -> Option<ReferenceObject<'_>> {
    let mut application_focus = None;
    let mut desktop_focus = None;
    for (application, bus) in mirror.applications() {
        let shell = is_gnome_shell(name_application(mirror, bus));
        for object in mirror.objects_of(application).filter(|view| {
            view.states.includes(State::Focused) && object_current(view.states) && !view.defunct()
        }) {
            let candidate = if shell && object.object_name == Some("Main stage") {
                &mut desktop_focus
            } else {
                &mut application_focus
            };
            let unique = candidate.is_none();
            *candidate = Some((object.id, unique));
        }
    }
    let (id, unique) = application_focus.or(desktop_focus)?;
    let (sender, path) = mirror.reference(id).filter(|_| unique)?;
    Some(ReferenceObject { sender, path })
}

impl ReaderLoop {
    /// Recover focus without moving the cursor or making a synthetic keypress.
    pub fn recover_startup_focus(&mut self) {
        let service = self.desk.live.service();
        let Some(focus) = startup_focus(service.mirror()) else {
            self.search_startup_focus();
            return;
        };
        let moment = FocusMoment {
            delivered_ns: self.desk.marker.now_ns(),
            time_bus: Instant::now(),
        };
        // the mirror that names the object is also the one that asks for it
        let Some(focus) = ObjectAddress::from_reference(focus) else {
            self.leave_rescued_focus();
            return;
        };
        let rescue = &mut self.announcement.rescue_focus;
        rescue.confirm(service, focus.as_reference(), moment);
        rescue.is_guess = true;
    }

    // Confirm a focus located by a search instead of an event.
    pub(super) fn confirm_found_focus(&mut self, sender: &str, path: &str) {
        let moment = FocusMoment {
            delivered_ns: self.desk.marker.now_ns(),
            time_bus: Instant::now(),
        };
        let object = ReferenceObject { sender, path };
        let rescue = &mut self.announcement.rescue_focus;
        rescue.confirm(self.desk.live.service(), object, moment);
    }

    /// Confirm and announce the focus before opening the event loop after a fault.
    ///
    /// # Errors
    /// The voice does not work.
    pub fn announce_startup_focus(&mut self) -> Result<bool, LoopError> {
        self.recover_startup_focus();
        while self.announcement.rescue_focus.in_progress() {
            self.advance_rescue_of_focus()?;
            let rescue = &self.announcement.rescue_focus;
            if rescue.in_progress()
                && !self
                    .desk
                    .live
                    .service()
                    .wait_focus_rescued(&rescue.request, PATIENCE_AT_START)
            {
                // Collect again in case a response arrived at the deadline. The loop goes on asking.
                self.advance_rescue_of_focus()?;
                break;
            }
        }
        Ok(self.journal.has_spoken())
    }

    // Thunderbird can restore the editor while the cached document is still stale.
    fn confirm_reply_focus(&mut self, delivered_value: u64) {
        let service = self.desk.live.service();
        let mirror = service.mirror();
        let sender = self.desk.bus.as_str();
        let path = self.desk.path.as_str();
        let Some(view) = mirror
            .id_of(sender, path)
            .and_then(|id| mirror.accessible_object(id))
        else {
            return;
        };
        if !view.states.includes(State::Stale)
            || view.states.includes(State::Obsolete)
            || !view.states.includes(State::Editable)
            || view.as_domain().role != domain::Role::DocumentWeb
            || !name_application(mirror, sender)
                .is_some_and(|name| name.eq_ignore_ascii_case("thunderbird"))
        {
            return;
        }
        let moment = FocusMoment {
            delivered_ns: delivered_value,
            time_bus: Instant::now(),
        };
        let object = ReferenceObject { sender, path };
        let rescue = &mut self.announcement.rescue_focus;
        rescue.confirm(service, object, moment);
    }

    /// Tells whether the recovered focus has a name that does not fit, so nobody can ask about it.
    pub(super) fn handle_rescue_of_focus(
        &mut self,
        delivered_value: u64,
        change_of_focus: bool,
    ) -> bool {
        let previous = self.announcement.rescue_focus.confirmation.candidate();
        let there_was_handoff = previous.is_some_and(|(object, moment)| {
            self.events
                .handoff_focus_after(object.as_reference(), moment.time_bus)
        });
        if change_of_focus || there_was_handoff {
            self.discard_rescue_of_focus();
            self.discard_initial_focus();
        }
        let Some((accessible_object, time_bus)) = self.events.rescued_focus() else {
            if change_of_focus {
                self.confirm_reply_focus(delivered_value);
            }
            self.note_lost_events();
            return false;
        };
        let was_taken = self.events.handoff_focus_after(accessible_object, time_bus);
        // the focus before may have lost its events too, and it goes on if this one is not real
        self.note_lost_events();
        let Some((accessible_object, _)) = self.events.rescued_focus() else {
            return false;
        };
        if was_taken {
            return false;
        }
        if ObjectAddress::from_reference(accessible_object).is_none() {
            // the place of before is not the one of the user any more
            self.desk.bus.clear();
            let _ = self.desk.bus.write_str(accessible_object.sender);
            self.desk.path.clear();
            let _ = self.desk.path.write_str(accessible_object.path);
            self.discard_rescue_of_focus();
            return true;
        }
        let moment = FocusMoment {
            delivered_ns: delivered_value,
            time_bus,
        };
        let rescue = &mut self.announcement.rescue_focus;
        rescue.confirm(self.desk.live.service(), accessible_object, moment);
        false
    }

    pub(super) fn advance_rescue_of_focus(&mut self) -> Result<(), LoopError> {
        if !self.announcement.rescue_focus.in_progress() {
            self.advance_focus_recheck()?;
        }
        let rescue = &mut self.announcement.rescue_focus;
        let service = self.desk.live.service();
        let turn = rescue.confirmation.turn(Instant::now(), |object| {
            service.mirror().application_layer(object.sender).is_none()
        });
        match turn {
            ConfirmationTurn::Nothing => {}
            ConfirmationTurn::Ask => rescue.ask(service),
            ConfirmationTurn::Collect => return self.collect_rescued_focus(),
            ConfirmationTurn::Leave => self.leave_rescued_focus(),
            ConfirmationTurn::GiveUp => {
                self.leave_rescued_focus();
                let notice = CommandNotice::UnknownFocus.text(self.desk.language);
                return self.queue_notice(Scope::UnknownFocus, notice);
            }
        }
        Ok(())
    }

    // Read the answer about the candidate, and make it the reader's focus if it has it.
    fn collect_rescued_focus(&mut self) -> Result<(), LoopError> {
        let rescue = &mut self.announcement.rescue_focus;
        let Some((object, moment)) = rescue.confirmation.candidate() else {
            return Ok(());
        };
        let object = object.as_reference();
        let service = self.desk.live.service();
        match service.advance_focus_rescued(&mut rescue.request, object) {
            Ok(StateFocusRescued::InProgress) => return Ok(()),
            Ok(StateFocusRescued::ConfirmedItem) => {}
            Ok(StateFocusRescued::Unanswered) => {
                rescue.confirmation.ask_later(Instant::now());
                return Ok(());
            }
            Ok(StateFocusRescued::Discarded) | Err(_) => {
                let was_guess = rescue.is_guess;
                self.leave_rescued_focus();
                if was_guess {
                    self.search_startup_focus();
                }
                return Ok(());
            }
        }
        rescue.confirmation.finish();
        self.announcement.descendant = DescendantActive::default();
        self.desk.bus.clear();
        self.desk.path.clear();
        let _ = self.desk.bus.write_str(object.sender);
        let _ = self.desk.path.write_str(object.path);
        // nothing is left to ask of the focus before, nor to look for in other applications
        self.discard_focus_recheck();
        self.discard_initial_focus();
        let filtered = self.desk.marker.now_ns();
        // The time since the event includes the answer of the application, which is not a delay.
        self.speak(moment.delivered_ns, filtered, None)
    }

    pub(super) fn discard_rescue_of_focus(&mut self) {
        self.discard_focus_recheck();
        self.leave_rescued_focus();
    }

    // Leave a focus that was not real. What was going to be asked of the one before goes on.
    fn leave_rescued_focus(&mut self) {
        let rescue = &mut self.announcement.rescue_focus;
        if rescue.confirmation.finish() {
            let service = self.desk.live.service();
            service.cancel_focus_rescued(&mut rescue.request);
        }
    }
}
