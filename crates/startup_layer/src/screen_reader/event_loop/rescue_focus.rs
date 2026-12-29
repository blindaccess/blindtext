//! Recovery of the last focus when its reserve in the AT-SPI channel runs out.

use std::error::Error;
use std::fmt::Write as _;
use std::time::{Duration, Instant};

use application_layer::focus_confirmation::{ConfirmationTurn, FocusConfirmation, FocusMoment};
use application_layer::waiting_speech::Scope;
use domain::{ObjectAddress, ReferenceObject, State, is_gnome_shell, object_current};
use infrastructure_atspi::mirror::Mirror;
use infrastructure_atspi::service::{RequestFocusRescued, ServiceMirror, StateFocusRescued};
use messages::command_notice::CommandNotice;

use super::{
    ReaderLoop, descendant::DescendantActive, focus_recheck::FocusRecheck,
    overview::name_application,
};

/// What the start of the reader waits for one answer. A slow one comes later to the loop.
const PATIENCE_AT_START: Duration = Duration::from_millis(250);

/// The question for a focus that has to be confirmed, and what decides when to ask it.
pub(super) struct RescueFocus {
    request: RequestFocusRescued,
    confirmation: FocusConfirmation,
    pub(super) recheck: FocusRecheck,
}

impl RescueFocus {
    pub(super) fn new() -> Self {
        Self {
            request: RequestFocusRescued::new(),
            confirmation: FocusConfirmation::default(),
            recheck: FocusRecheck::new(),
        }
    }

    pub(super) fn in_progress(&self) -> bool {
        self.confirmation.candidate().is_some()
    }

    // Take an object to confirm before making it the reader's focus, and ask for its state.
    fn confirm(
        &mut self,
        service: &mut ServiceMirror,
        object: ReferenceObject<'_>,
        moment: FocusMoment,
    ) {
        service.cancel_focus_rescued(&mut self.request);
        self.confirmation.begin(object, moment, Instant::now());
        self.ask(service);
    }

    // Ask for the state of the object, or leave it for a bit later if there is no room.
    fn ask(&mut self, service: &mut ServiceMirror) {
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
    let (sender, file_path) = mirror.reference(id).filter(|_| unique)?;
    Some(ReferenceObject { sender, file_path })
}

impl ReaderLoop {
    // Recover focus without moving the cursor or making a synthetic keypress.
    pub(in crate::screen_reader) fn recover_startup_focus(&mut self) {
        let service = self.live.service();
        let Some(focus) = startup_focus(service.mirror()) else {
            self.search_startup_focus();
            return;
        };
        let moment = FocusMoment {
            delivered_ns: self.indicator.now_ns(),
            time_bus: Instant::now(),
        };
        // the mirror that names the object is also the one that asks for it
        let Some(focus) = ObjectAddress::from_reference(focus) else {
            self.leave_rescued_focus();
            return;
        };
        let rescue = &mut self.announcement.rescue_focus;
        rescue.confirm(service, focus.as_reference(), moment);
    }

    // Confirm a focus located by a search instead of an event.
    pub(super) fn confirm_found_focus(&mut self, sender: &str, file_path: &str) {
        let moment = FocusMoment {
            delivered_ns: self.indicator.now_ns(),
            time_bus: Instant::now(),
        };
        let object = ReferenceObject { sender, file_path };
        let rescue = &mut self.announcement.rescue_focus;
        rescue.confirm(self.live.service(), object, moment);
    }

    // Confirm and announce the focus before opening the event loop after a fault.
    pub(in crate::screen_reader) fn announce_startup_focus(
        &mut self,
    ) -> Result<bool, Box<dyn Error>> {
        self.recover_startup_focus();
        while self.announcement.rescue_focus.in_progress() {
            self.advance_rescue_of_focus()?;
            let rescue = &self.announcement.rescue_focus;
            if rescue.in_progress()
                && !self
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
        let service = self.live.service();
        let mirror = service.mirror();
        let sender = self.bus.as_str();
        let file_path = self.file_path.as_str();
        let Some(view) = mirror
            .id_of(sender, file_path)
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
        let object = ReferenceObject { sender, file_path };
        let rescue = &mut self.announcement.rescue_focus;
        rescue.confirm(service, object, moment);
    }

    pub(super) fn handle_rescue_of_focus(&mut self, delivered_value: u64, change_of_focus: bool) {
        let previous = self.announcement.rescue_focus.confirmation.candidate();
        let there_was_handoff = previous.is_some_and(|(object, moment)| {
            self.verification_batch
                .handoff_focus_after(object.as_reference(), moment.time_bus)
        });
        if change_of_focus || there_was_handoff {
            self.discard_rescue_of_focus();
            self.discard_initial_focus();
        }
        let Some((accessible_object, time_bus)) = self.verification_batch.rescued_focus() else {
            if change_of_focus {
                self.confirm_reply_focus(delivered_value);
            }
            self.note_lost_events();
            return;
        };
        let was_taken = self
            .verification_batch
            .handoff_focus_after(accessible_object, time_bus);
        // the focus before may have lost its events too, and it goes on if this one is not real
        self.note_lost_events();
        let Some((accessible_object, _)) = self.verification_batch.rescued_focus() else {
            return;
        };
        if was_taken {
            return;
        }
        let moment = FocusMoment {
            delivered_ns: delivered_value,
            time_bus,
        };
        let rescue = &mut self.announcement.rescue_focus;
        rescue.confirm(self.live.service(), accessible_object, moment);
    }

    pub(super) fn advance_rescue_of_focus(&mut self) -> Result<(), Box<dyn Error>> {
        if !self.announcement.rescue_focus.in_progress() {
            self.advance_focus_recheck()?;
        }
        let rescue = &mut self.announcement.rescue_focus;
        let service = self.live.service();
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
                let notice = CommandNotice::UnknownFocus.text(self.voice.language());
                return self.queue_notice(Scope::of_application(self.bus.as_str()), notice);
            }
        }
        Ok(())
    }

    // Read the answer about the candidate, and make it the reader's focus if it has it.
    fn collect_rescued_focus(&mut self) -> Result<(), Box<dyn Error>> {
        let rescue = &mut self.announcement.rescue_focus;
        let Some((object, moment)) = rescue.confirmation.candidate() else {
            return Ok(());
        };
        let object = object.as_reference();
        let service = self.live.service();
        match service.advance_focus_rescued(&mut rescue.request, object) {
            Ok(StateFocusRescued::InProgress) => return Ok(()),
            Ok(StateFocusRescued::ConfirmedItem) => {}
            Ok(StateFocusRescued::Unanswered) => {
                rescue.confirmation.ask_later(Instant::now());
                return Ok(());
            }
            Ok(StateFocusRescued::Discarded) | Err(_) => {
                self.leave_rescued_focus();
                return Ok(());
            }
        }
        rescue.confirmation.finish();
        self.announcement.descendant = DescendantActive::default();
        self.bus.clear();
        self.file_path.clear();
        let _ = self.bus.write_str(object.sender);
        let _ = self.file_path.write_str(object.file_path);
        // nothing is left to ask of the focus before
        self.discard_focus_recheck();
        let filtered = self.indicator.now_ns();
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
            let service = self.live.service();
            service.cancel_focus_rescued(&mut rescue.request);
        }
    }
}
