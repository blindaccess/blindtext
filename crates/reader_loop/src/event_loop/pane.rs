//! the notice of an activated window that carries no focus (f11.008).
//!
//! when a `window:activate` arrives, a short deadline is waited for the focus of the focusable
//! object in that window; that focus already states the window among its new ancestors (f11.009).
//! if none arrives —a window with nothing focusable— only «name, window» is said.
//!
//! the deadline does not poll: it is added to the loop's single wait point (decision 0050) and
//! checked on return. a focus from any window cancels the notice: if focus went elsewhere, the
//! activation did not take, and saying the old window after the other focus would be confusing.

use crate::LoopError;
use std::time::Instant;

use application_layer::{
    SpeechRefusal,
    known_objects::shell::is_object_internal_of_shell,
    marks::Stage,
    queries::EventBatch,
    waiting_speech::{NoticeText, Scope},
    window_notice::ActivatedWindow,
};
use domain::{
    AccessibleObject, ClassAnnouncement, Happening, ObjectId, Role, State, WindowChange,
    object_current,
};
use messages::speak_focus::write_focus;

use super::ReaderLoop;

impl ReaderLoop {
    pub(super) fn window_of_focus_disabled(&self) -> bool {
        let last_focus = &self.announcement.last_focus;
        let Some(pane) = last_focus.place().map(|last| last.window) else {
            return false;
        };
        last_focus.left_window() == Some(pane)
            || self
                .desk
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
            let mirror = self.desk.live.service_ref().mirror();
            for (event, delivered_value) in self.events.told() {
                let is_activation = match event.what {
                    Happening::Window(WindowChange::Activated, _) => true,
                    Happening::Window(change, _) if change.leaves() => false,
                    _ => continue,
                };
                let source = event.source;
                let Some(id) = mirror.id_of(source.sender, source.path) else {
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
        self.follow_window_of_retry(activation.map(|(id, _)| id), disabling.map(|(id, _)| id));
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

    // The name of a control that waits for the voice is only for its own window.
    fn follow_window_of_retry(&mut self, activated: Option<ObjectId>, left: Option<ObjectId>) {
        let Some(pane) = self.pane_of_focus() else {
            return;
        };
        if activated.or(left).is_some() {
            let is_back = activated == Some(pane);
            let is_replaced = activated.is_some() && !is_back;
            let is_left = !is_back && left == Some(pane);
            self.retry.follow_window(is_left, is_replaced);
        }
    }

    // Leave the notice of a window that is not in front any more. Its next activation brings it back.
    fn cancel_notice_of_window_inactive(&mut self) {
        for (event, _) in self.events.told() {
            if matches!(event.what, Happening::Window(change, _) if change.leaves()) {
                self.window_notice.leave(event.source);
            }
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
            .desk
            .live
            .service_ref()
            .mirror()
            .id_of(window.sender, window.path)
            .is_some_and(|id| {
                // the current focus is already inside, or its last announcement was with this
                // window as ancestor: in both cases the window has already been said
                last_focus.ancestors.are_around(id) || last.is_some_and(|last| last.window == id)
            });
        if already_said {
            // another window that was about to be said is not in front any more
            self.window_notice.clear();
            return;
        }
        let title = self.prewarm.windows.title();
        self.window_notice
            .await_focus(*activation, title, Instant::now());
    }

    // The window of this focus, if its title came with its activation.
    pub(super) fn take_titled_window(&mut self) -> Option<ActivatedWindow> {
        let bus = self.desk.bus.as_str();
        self.window_notice.take_titled(bus, Instant::now())
    }

    /// a focus arrived: the activated window's notice is no longer needed.
    pub(super) fn cancel_window_per_focus(&mut self) {
        self.window_notice.clear();
    }

    /// when the pending notice expires, so that the loop's wait respects it.
    pub(super) fn timeout_window(&self) -> Option<Instant> {
        self.window_notice.deadline()
    }

    /// if the activated window's deadline expired, says «name, window» with what the mirror knows.
    pub(super) fn advance_window(&mut self, currently: Instant) -> Result<(), LoopError> {
        let Some(pane) = self.window_notice.take_due(currently) else {
            return Ok(());
        };
        self.say_window(&pane)
    }

    // Tell whether an activated window is still the one of the user, who may already be somewhere
    // else although nothing there has told it yet.
    fn is_in_front(&self, bus: &str, window: &AccessibleObject<'_>) -> bool {
        let mirror = self.desk.live.service_ref().mirror();
        self.announcement.last_focus.left_window() != Some(window.id)
            && !window.states.includes(State::Minimized)
            && object_current(window.states)
            && !is_object_internal_of_shell(mirror, bus, window)
    }

    // The mirror does not have the window yet. It is awaited, and then said by the title of its activation:
    // if it were not in front any more, its notice would have gone with it.
    fn say_unknown_window(&mut self, window: &ActivatedWindow) -> Result<(), LoopError> {
        let waits = self
            .window_notice
            .await_card(window.clone(), Instant::now());
        if waits || window.title().trim().is_empty() {
            return Ok(());
        }
        let mut text = NoticeText::new();
        let _ = write_focus(
            &mut text,
            Some(window.title()),
            Role::Pane,
            self.desk.language,
        );
        self.speak_in(
            Scope::UnknownFocus,
            text.as_str(),
            ClassAnnouncement::WindowWithoutFocus,
        )
        .map(|_| ())
    }

    /// arms and says the window's phrase, without a second part: the window alone adds no data.
    fn say_window(&mut self, pane: &ActivatedWindow) -> Result<(), LoopError> {
        let window = pane.address().as_reference();
        let mirror = self.desk.live.service_ref().mirror();
        let Some(view) = mirror
            .id_of(window.sender, window.path)
            .and_then(|id| mirror.accessible_object(id))
        else {
            return self.say_unknown_window(pane);
        };
        let accessible_object = view.as_domain();
        if !self.is_in_front(window.sender, &accessible_object) {
            return Ok(());
        }
        self.desk.phrase.clear();
        let (name, role) = (accessible_object.object_name, accessible_object.role);
        let window = accessible_object.id;
        if write_focus(&mut self.desk.phrase, name, role, self.desk.language).is_err() {
            return Ok(());
        }
        let cause = self.desk.causes.new_cause();
        self.voice.assign_cause(cause);
        match self.voice.announce(
            self.desk.phrase.as_str(),
            ClassAnnouncement::WindowWithoutFocus,
        ) {
            Ok(()) => {
                self.desk.marker.stamp(Stage::OrderTOSpeech, cause);
                self.journal.note(cause, self.desk.phrase.as_str());
                self.awaited.await_first(cause);
                self.awaited.note_order(Instant::now());
            }
            Err(SpeechRefusal::NoRoom) => {
                let scope = Scope::Window(window);
                self.keep_unsaid(scope, self.desk.phrase.clone().as_str());
            }
            Err(SpeechRefusal::Unsayable) => {
                self.counters.declined_items += 1;
            }
            Err(error) => return Err(error.into()),
        }
        Ok(())
    }
}
