//! Recovery of the last focus when its reserve in the AT-SPI channel runs out.

use std::error::Error;
use std::fmt::Write as _;
use std::time::{Duration, Instant};

use domain::{State, TextFixed, is_gnome_shell, object_current};
use infrastructure_atspi::input_event::ReferenceObject;
use infrastructure_atspi::mirror::Mirror;
use infrastructure_atspi::service::{RequestFocusRescued, ServiceMirror, StateFocusRescued};
use messages::command_notice::CommandNotice;

use super::source_items::unsaid::Scope;
use super::{
    CAPACITY_REFERENCE, ReaderLoop, descendant::DescendantActive, focus_recheck::FocusRecheck,
    overview::name_application,
};

/// How long the reader insists on confirming a focus before it says that nobody can.
const LONGEST_CONFIRMATION: Duration = Duration::from_secs(6);
/// Pause before asking again an application that had no room for the question, or gave no answer.
const PAUSE_TO_ASK: Duration = Duration::from_millis(50);
/// What the start of the reader waits for one answer. A slow one comes later to the loop.
const PATIENCE_AT_START: Duration = Duration::from_millis(250);

#[derive(Clone, Copy)]
struct MomentOfRescue {
    delivered_value: u64,
    time_bus: Instant,
}

/// Keeps the request reference until the current state of that object is received.
pub(super) struct RescueFocus {
    request: RequestFocusRescued,
    bus: TextFixed<CAPACITY_REFERENCE>,
    file_path: TextFixed<CAPACITY_REFERENCE>,
    pending: Option<MomentOfRescue>,
    /// When the confirmation began, and when to ask again if there is no question on its way.
    since: Instant,
    ask_at: Option<Instant>,
    pub(super) recheck: FocusRecheck,
}

impl RescueFocus {
    pub(super) fn new_item() -> Self {
        Self {
            request: RequestFocusRescued::new_item(),
            bus: TextFixed::new_item(),
            file_path: TextFixed::new_item(),
            pending: None,
            since: Instant::now(),
            ask_at: None,
            recheck: FocusRecheck::new(),
        }
    }

    fn accessible_object(&self) -> ReferenceObject<'_> {
        ReferenceObject {
            sender: self.bus.as_str(),
            file_path: self.file_path.as_str(),
        }
    }

    fn store_value(&mut self, accessible_object: ReferenceObject<'_>) -> bool {
        self.bus.clear();
        self.file_path.clear();
        let _ = self.bus.write_str(accessible_object.sender);
        let _ = self.file_path.write_str(accessible_object.file_path);
        !self.bus.trimmed() && !self.file_path.trimmed()
    }

    pub(super) const fn in_progress(&self) -> bool {
        self.pending.is_some()
    }

    // Revalidate the stored reference before making it the reader's focus.
    fn confirm_stored(&mut self, service: &mut ServiceMirror, moment: Option<MomentOfRescue>) {
        service.cancel_focus_rescued(&mut self.request);
        self.pending = moment;
        self.since = Instant::now();
        self.ask(service);
    }

    // Ask for the state of the stored object, now or a bit later if there is no room.
    fn ask(&mut self, service: &mut ServiceMirror) {
        self.ask_at = None;
        if self.pending.is_none() {
            return;
        }
        let object = ReferenceObject {
            sender: self.bus.as_str(),
            file_path: self.file_path.as_str(),
        };
        if service
            .start_focus_rescued(&mut self.request, object)
            .is_err()
        {
            self.ask_at = Some(Instant::now() + PAUSE_TO_ASK);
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
        let rescue = &mut self.announcement.rescue_focus;
        let moment = rescue.store_value(focus).then(|| MomentOfRescue {
            delivered_value: self.indicator.now_ns(),
            time_bus: Instant::now(),
        });
        rescue.confirm_stored(service, moment);
    }

    // Confirm a focus located by a search instead of an event.
    pub(super) fn confirm_found_focus(&mut self, sender: &str, file_path: &str) {
        let rescue = &mut self.announcement.rescue_focus;
        let moment = rescue
            .store_value(ReferenceObject { sender, file_path })
            .then(|| MomentOfRescue {
                delivered_value: self.indicator.now_ns(),
                time_bus: Instant::now(),
            });
        rescue.confirm_stored(self.live.service(), moment);
    }

    // Confirm and announce the focus before opening the event loop after a fault.
    pub(in crate::screen_reader) fn announce_startup_focus(
        &mut self,
    ) -> Result<bool, Box<dyn Error>> {
        self.recover_startup_focus();
        while self.announcement.rescue_focus.pending.is_some() {
            self.advance_rescue_of_focus()?;
            let rescue = &self.announcement.rescue_focus;
            if rescue.pending.is_some()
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
            .id_de(sender, file_path)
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
        let rescue = &mut self.announcement.rescue_focus;
        let moment = rescue
            .store_value(ReferenceObject { sender, file_path })
            .then(|| MomentOfRescue {
                delivered_value,
                time_bus: Instant::now(),
            });
        rescue.confirm_stored(service, moment);
    }

    pub(super) fn handle_rescue_of_focus(&mut self, delivered_value: u64, change_of_focus: bool) {
        let previous = &self.announcement.rescue_focus;
        let there_was_handoff = previous.pending.is_some_and(|pending| {
            self.verification_batch
                .handoff_focus_after(previous.accessible_object(), pending.time_bus)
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
        let rescue_event = &mut self.announcement.rescue_focus;
        let service = self.live.service();
        let moment = rescue_event
            .store_value(accessible_object)
            .then_some(MomentOfRescue {
                delivered_value,
                time_bus,
            });
        rescue_event.confirm_stored(service, moment);
    }

    pub(super) fn advance_rescue_of_focus(&mut self) -> Result<(), Box<dyn Error>> {
        if self.announcement.rescue_focus.pending.is_none() {
            self.advance_focus_recheck()?;
        }
        let rescue_event = &mut self.announcement.rescue_focus;
        let Some(pending) = rescue_event.pending else {
            return Ok(());
        };
        if let Some(when) = rescue_event.ask_at {
            return self.ask_rescued_focus_again(when);
        }
        let accessible_object = ReferenceObject {
            sender: rescue_event.bus.as_str(),
            file_path: rescue_event.file_path.as_str(),
        };
        match self
            .live
            .service()
            .advance_focus_rescued(&mut rescue_event.request, accessible_object)
        {
            Ok(StateFocusRescued::InProgress) => return Ok(()),
            Ok(StateFocusRescued::ConfirmedItem) => {}
            Ok(StateFocusRescued::Unanswered) => {
                rescue_event.ask_at = Some(Instant::now() + PAUSE_TO_ASK);
                return Ok(());
            }
            Ok(StateFocusRescued::Discarded) | Err(_) => {
                self.leave_rescued_focus();
                return Ok(());
            }
        }
        rescue_event.pending = None;
        self.announcement.descendant = DescendantActive::default();
        self.bus.clear();
        self.file_path.clear();
        let _ = self.bus.write_str(accessible_object.sender);
        let _ = self.file_path.write_str(accessible_object.file_path);
        // nothing is left to ask of the focus before
        self.discard_focus_recheck();
        let filtered = self.indicator.now_ns();
        // The time since the event includes the answer of the application, which is not a delay.
        self.speak(pending.delivered_value, filtered, None)
    }

    // Insist on a focus that nobody has confirmed nor denied, and say it if it cannot be known.
    fn ask_rescued_focus_again(&mut self, when: Instant) -> Result<(), Box<dyn Error>> {
        let rescue = &mut self.announcement.rescue_focus;
        let service = self.live.service();
        if Instant::now() < when {
            return Ok(());
        }
        // an application that has gone leaves no focus
        let is_gone = service
            .mirror()
            .application_layer(rescue.bus.as_str())
            .is_none();
        if !is_gone && rescue.since.elapsed() < LONGEST_CONFIRMATION {
            rescue.ask(service);
            return Ok(());
        }
        self.leave_rescued_focus();
        if is_gone {
            return Ok(());
        }
        let notice = CommandNotice::UnknownFocus.text(self.voice.language());
        self.queue_notice(Scope::of_application(self.bus.as_str()), notice)
    }

    pub(super) fn discard_rescue_of_focus(&mut self) {
        self.discard_focus_recheck();
        self.leave_rescued_focus();
    }

    // Leave a focus that was not real. What was going to be asked of the one before goes on.
    fn leave_rescued_focus(&mut self) {
        let rescue_event = &mut self.announcement.rescue_focus;
        if rescue_event.pending.take().is_some() {
            self.live
                .service()
                .cancel_focus_rescued(&mut rescue_event.request);
        }
    }
}
