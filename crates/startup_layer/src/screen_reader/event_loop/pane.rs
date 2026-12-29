//! the notice of an activated window that carries no focus (f11.008).
//!
//! when a `window:activate` arrives, a short deadline is waited for the focus of the focusable
//! object in that window; that focus already states the window among its new ancestors (f11.009).
//! if none arrives —a window with nothing focusable— only «name, window» is said.
//!
//! the deadline does not poll: it is added to the loop's single wait point (decision 0050) and
//! checked on return. a focus from any window cancels the notice: if focus went elsewhere, the
//! activation did not take, and saying the old window after the other focus would be confusing.

use std::error::Error;
use std::fmt::Write as _;
use std::time::{Duration, Instant};

use application_layer::waiting_speech::Scope;
use domain::{
    AccessibleObject, ClassAnnouncement, ObjectAddress, State, TextFixed, object_current,
};
use infrastructure_speech::ErrorEngineSpeech;
use messages::speak_focus::write_focus;

use super::{CAPACITY_REFERENCE, ReaderLoop};
use crate::screen_reader::stages::Stage;

/// how long a focus within the activated window is waited for before it is said alone.
pub(super) const TIMEOUT_WINDOW: Duration = Duration::from_millis(150);

/// the activated window waiting on its deadline: where to take it from the mirror and when to
/// expire.
pub(super) struct PendingWindow {
    bus: TextFixed<CAPACITY_REFERENCE>,
    file_path: TextFixed<CAPACITY_REFERENCE>,
    title: TextFixed<CAPACITY_REFERENCE>,
    deadline: Instant,
}

impl PendingWindow {
    fn new(bus: &str, file_path: &str, deadline: Instant) -> Option<Self> {
        if bus.is_empty() || file_path.is_empty() {
            return None;
        }
        let mut pane = Self {
            bus: TextFixed::new(),
            file_path: TextFixed::new(),
            title: TextFixed::new(),
            deadline,
        };
        // The fixed buffers never return an error.
        let _ = pane.bus.write_str(bus);
        let _ = pane.file_path.write_str(file_path);
        (!pane.bus.trimmed() && !pane.file_path.trimmed()).then_some(pane)
    }

    // The title that the activation brought.
    pub(super) fn title(&self) -> &str {
        self.title.as_str()
    }

    // The window itself, to know it among the ancestors of a later control.
    pub(super) fn reference(&self) -> Option<ObjectAddress> {
        ObjectAddress::from_reference(infrastructure_atspi::input_event::ReferenceObject {
            sender: self.bus.as_str(),
            file_path: self.file_path.as_str(),
        })
    }
}

impl ReaderLoop {
    pub(super) fn window_of_focus_disabled(&self) -> bool {
        let last_focus = &self.announcement.last_focus;
        let Some(pane) = last_focus.place().map(|last| last.window) else {
            return false;
        };
        last_focus.left_window() == Some(pane)
            || self
                .live
                .service_ref()
                .mirror()
                .accessible_object(pane)
                .is_some_and(|view| view.states.includes(State::Minimized))
    }

    /// follows the activation and deactivation of windows in the batch to know when the last
    /// announcement stopped being valid: when the user went elsewhere and came back, the same
    /// phrase is said again; while they do not leave, the repeated focus keeps being discarded.
    ///
    /// an activated window is forgotten by itself in the compositor's handover (opening a window
    /// deactivates and reactivates it in one movement): those changes do not count.
    pub(super) fn note_change_of_window(&mut self) {
        let mut activation = None;
        let mut disabling = None;
        {
            let mirror = self.live.service_ref().mirror();
            for (input_event, _, delivered_value) in self.verification_batch.displayable_with_time()
            {
                let is_activation = match (input_event.class_kind, input_event.value_type) {
                    ("Window", "Activate") => true,
                    ("Window", "Deactivate" | "Minimize" | "Close" | "Destroy") => false,
                    _ => continue,
                };
                let Some(id) = mirror.id_of(
                    input_event.accessible_object.sender,
                    input_event.accessible_object.file_path,
                ) else {
                    // a window the mirror does not yet know cannot be compared
                    continue;
                };
                if is_activation {
                    activation = Some((id, delivered_value));
                } else {
                    disabling = Some((id, delivered_value));
                }
            }
        }
        let last_focus = &mut self.announcement.last_focus;
        if last_focus.follow_windows(activation, disabling) {
            self.forget_announcement();
        }
        if let Some((pane, _)) = activation {
            // the title of a window that is not in front any more has nobody to hear it
            let unsaid = &mut self.announcement.unsaid;
            unsaid.leave_if(|scope| matches!(scope, Scope::Window(window) if window != pane));
        }
        self.cancel_notice_of_window_inactive();
        self.leave_title_of_window();
    }

    fn cancel_notice_of_window_inactive(&mut self) {
        if self.pane.as_ref().is_some_and(|pending| {
            self.verification_batch
                .displayable()
                .any(|(input_event, _)| {
                    input_event.class_kind == "Window"
                        && matches!(input_event.value_type, "Minimize" | "Close" | "Destroy")
                        && input_event.accessible_object.sender == pending.bus.as_str()
                        && input_event.accessible_object.file_path == pending.file_path.as_str()
                })
        }) {
            self.pane = None;
        }
    }

    /// discards the last announcement and the remembered ancestor chain: the next focus says the
    /// window and the context again, as the first time.
    pub(super) fn forget_announcement(&mut self) {
        self.announcement.last_focus.forget();
        self.announcement.titled = None;
    }

    /// leaves pending the notice of the window just activated, if the batch brought one.
    ///
    /// if the current focus is already inside that window, it is not armed: the window was already
    /// said as a new ancestor (or is said with that focus) and repeating it would be noise. this
    /// happens when the compositor sends the activation after the focus, as in a window that opens
    /// already focused.
    pub(super) fn note_window_activated(&mut self) {
        let Some(activation) = self.prewarm.windows.activated() else {
            return;
        };
        let window = activation.as_reference();
        let last_focus = &self.announcement.last_focus;
        let last = last_focus.place();
        let already_said = self
            .live
            .service_ref()
            .mirror()
            .id_of(window.sender, window.file_path)
            .is_some_and(|id| {
                // the current focus is already inside, or its last announcement was with this
                // window as ancestor: in both cases the window has already been said
                last_focus.ancestors.are_around(id) || last.is_some_and(|last| last.window == id)
            });
        if already_said {
            // another window that was about to be said is not in front any more
            self.pane = None;
            return;
        }
        let deadline = Instant::now() + TIMEOUT_WINDOW;
        self.pane = PendingWindow::new(window.sender, window.file_path, deadline);
        if let Some(pane) = self.pane.as_mut() {
            pane.title = *self.prewarm.windows.title();
        }
    }

    // Limit the fallback to the next focus from this application.
    pub(super) fn take_titled_window(&mut self) -> Option<PendingWindow> {
        self.pane.take().filter(|pane| {
            pane.bus.as_str() == self.bus.as_str()
                && !pane.title.is_empty()
                && !pane.title.trimmed()
                && Instant::now() <= pane.deadline
        })
    }

    /// a focus arrived: the activated window's notice is no longer needed.
    pub(super) fn cancel_window_per_focus(&mut self) {
        self.pane = None;
    }

    /// when the pending notice expires, so that the loop's wait respects it.
    pub(super) fn timeout_window(&self) -> Option<Instant> {
        self.pane.as_ref().map(|pane| pane.deadline)
    }

    /// if the activated window's deadline expired, says «name, window» with what the mirror knows.
    pub(super) fn advance_window(&mut self, currently: Instant) -> Result<(), Box<dyn Error>> {
        let expired_deadline = self
            .pane
            .as_ref()
            .is_some_and(|pane| currently >= pane.deadline);
        if !expired_deadline {
            return Ok(());
        }
        let Some(pane) = self.pane.take() else {
            return Ok(());
        };
        self.say_window(&pane)
    }

    // Tell whether an activated window is still the one of the user, who may already be somewhere
    // else although nothing there has told it yet.
    fn is_in_front(&self, bus: &str, window: &AccessibleObject<'_>) -> bool {
        let mirror = self.live.service_ref().mirror();
        self.announcement.last_focus.left_window() != Some(window.id)
            && !window.states.includes(State::Minimized)
            && object_current(window.states)
            && !super::overview::is_object_internal_of_shell(mirror, bus, window)
    }

    /// arms and says the window's phrase, without a second part: the window alone adds no data.
    fn say_window(&mut self, pane: &PendingWindow) -> Result<(), Box<dyn Error>> {
        let mirror = self.live.service_ref().mirror();
        let Some(view) = mirror
            .id_of(pane.bus.as_str(), pane.file_path.as_str())
            .and_then(|id| mirror.accessible_object(id))
        else {
            // the window is not yet in the mirror: the next focus will say it as an ancestor
            return Ok(());
        };
        let accessible_object = view.as_domain();
        if !self.is_in_front(pane.bus.as_str(), &accessible_object) {
            return Ok(());
        }
        self.phrase.clear();
        let (name, role) = (accessible_object.object_name, accessible_object.role);
        let window = accessible_object.id;
        if write_focus(&mut self.phrase, name, role, self.voice.language()).is_err() {
            return Ok(());
        }
        let cause = self.origin_state.new_cause();
        self.voice.assign_cause(cause);
        match super::super::speech_output::announce(
            &mut self.voice,
            self.phrase.as_str(),
            ClassAnnouncement::WindowWithoutFocus,
        ) {
            Ok(()) => {
                self.indicator.stamp(Stage::OrderTOSpeech, cause);
                self.journal.note(cause, self.phrase.as_str());
                self.awaited.await_first(cause);
                self.awaited.note_order(Instant::now());
            }
            Err(ErrorEngineSpeech::QueueFull) => {
                let scope = Scope::Window(window);
                self.keep_unsaid(scope, self.phrase.clone().as_str());
            }
            Err(ErrorEngineSpeech::TextLong | ErrorEngineSpeech::TextWithNul) => {
                self.counters.declined_items += 1;
            }
            Err(error) => return Err(error.into()),
        }
        Ok(())
    }
}
