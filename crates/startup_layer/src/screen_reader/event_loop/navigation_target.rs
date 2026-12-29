//! the batch reading that says what the last focus change was and when the bus received it.
//!
//! the batch brings the events already decoded and sorted; here the last affirmative
//! `object:state-changed:focused` of the focused object is copied into the loop's buffers, without
//! reserving memory. the buffers are fixed-size texts: if the bus name or the path do not fit, the
//! reference is truncated and cannot be used to search the mirror, so the focus is discarded and
//! counted. the bus reception time is that of the last of those events: with it the loop measures
//! the core's lag and decides whether a pass arrived overloaded.

use std::error::Error;
use std::time::Instant;

use domain::{ObjectId, State, is_role_window, object_current, repeats_focus};
use infrastructure_atspi::navigation_target::{Privacy, ancestors_in, privacy_of};
use infrastructure_speech::ErrorEngineSpeech;

use super::super::overload::is_overload;
use super::super::stages::Stage;
use super::batch::Said;
use super::source_items::unsaid::Scope;
use super::spoken_text::FirstPart;
use super::{MAXIMUM_ANCESTORS, WITHOUT_ANCESTOR};
use messages::command_notice::CommandNotice;
use messages::speak_focus::FocusParts;

/// the focus to be announced: its object, its window, and whether the object is a window.
///
/// the last announcement is remembered only for objects that are not windows: the foci that fall on
/// the compositor's frame do not count as a user announcement and do not overwrite the memory.
#[derive(Debug, Clone, Copy)]
struct FocusAnnounced {
    pane: ObjectId,
    accessible_object: ObjectId,
    is_window: bool,
    /// the object is neither stale nor outdated: one that is is not announced.
    current_state: bool,
}
impl super::ReaderLoop {
    /// the marks of the event's arrival: received from the queue and filtered from the batch. the
    /// times were taken before the cause existed; here they are attached.
    fn mark_arrival(&mut self, cause: u32, delivered_value: u64, filtered: u64) {
        self.indicator
            .mark_in(Stage::EventReceived, cause, delivered_value);
        self.indicator
            .mark_in(Stage::EventFiltered, cause, filtered);
    }

    /// the current focus: its window, its object, and whether the object is a window, without
    /// reserving.
    ///
    /// the window is the nearest ancestor with a window role; if the object has no window above it,
    /// it is the object itself.
    fn window_and_object(&mut self) -> Option<FocusAnnounced> {
        let mirror = self.live.service_ref().mirror();
        let accessible_object = mirror.id_de(self.bus.as_str(), self.file_path.as_str())?;
        let view = mirror.accessible_object(accessible_object)?;
        let mut string = [WITHOUT_ANCESTOR; MAXIMUM_ANCESTORS];
        let length = ancestors_in(mirror, accessible_object, &mut string);
        let (pane, minimized) = string[..length]
            .iter()
            .rev()
            .copied()
            .find_map(|ancestor| {
                let view = mirror.accessible_object(ancestor)?;
                is_role_window(view.role)
                    .then_some((ancestor, view.states.includes(State::Minimized)))
            })
            .unwrap_or((accessible_object, view.states.includes(State::Minimized)));
        Some(FocusAnnounced {
            pane,
            accessible_object,
            is_window: is_role_window(view.role),
            current_state: object_current(view.states) && !minimized,
        })
    }

    // The window of the focus, once the mirror knows it.
    pub(super) fn pane_of_focus(&mut self) -> Option<ObjectId> {
        self.window_and_object().map(|couple| couple.pane)
    }

    pub(super) fn focus_current(&self) -> Option<ObjectId> {
        let mirror = self.live.service_ref().mirror();
        let id = mirror.id_de(self.bus.as_str(), self.file_path.as_str())?;
        let accessible_object = mirror.accessible_object(id)?;
        let descendant_active = self
            .announcement
            .descendant
            .origin_state()
            .and_then(|origin_state| mirror.accessible_object(origin_state))
            .is_some_and(|origin_state| object_current(origin_state.states));
        let window_disabled = self.window_of_focus_disabled();
        (object_current(accessible_object.states)
            && (accessible_object.states.includes(State::Focused) || descendant_active)
            && !window_disabled)
            .then_some(id)
    }

    /// Tells whether the focus and what it is in are known to be public now.
    pub(super) fn is_focus_public(&self) -> bool {
        let mirror = self.live.service_ref().mirror();
        self.focus_current()
            .is_some_and(|focus| privacy_of(mirror, focus) == Privacy::Public)
    }

    /// says whether the current focus repeats the last announcement: same object, same window, and
    /// the object is not a window (foci in the compositor's frame do not count as an announcement).
    fn repeats_the_announcement(&self, couple: Option<&FocusAnnounced>) -> bool {
        couple.is_some_and(|couple| {
            repeats_focus(
                self.announcement.couple,
                (couple.pane, couple.accessible_object, couple.is_window),
            )
        })
    }

    // Skip an obsolete object, or a focus that returns to the last announced one: the compositor
    // delivers focuses of its own frame in between. What was not heard is said again.
    fn skips_focus(&mut self, couple: Option<&FocusAnnounced>) -> bool {
        if self.repeats_the_announcement(couple) {
            if !self.announcement.stale {
                // the focus did arrive: the activated window no longer has to be said alone
                self.cancel_window_per_focus();
                (self.ancestors_previous, self.ancestors_previous_long) = self.announcement.context;
                return true;
            }
            self.olvidar_announcement();
        }
        couple.is_some_and(|couple| !couple.current_state)
    }

    // Note that a new focus is about to cut the last announcement, or the rest of it.
    fn note_cut_announcement(&mut self) {
        self.announcement.stale |= self.voice.active() || self.there_is_continuation_of_focus();
    }

    /// remembers the announcement just spoken so as not to repeat it, and when it was said: a user
    /// window change, after the compositor's handover, makes it old. a window announcement does not
    /// replace or erase the memory: thus the focus that returns to the same object after the
    /// compositor frame finds its last announcement intact.
    fn remember_announcement(&mut self, couple: Option<&FocusAnnounced>) {
        let Some(couple) = couple.filter(|couple| !couple.is_window) else {
            return;
        };
        self.announcement.couple = Some((couple.pane, couple.accessible_object));
        self.announcement.context = (self.ancestors_previous, self.ancestors_previous_long);
        self.announcement.when = Instant::now();
        self.announcement.stale = false;
    }

    // Learn the window of the last announcement, so that a repeated focus is recognized.
    pub(super) fn correct_remembered_window(&mut self) {
        let found = self.window_and_object();
        if let (Some(found), Some((pane, object))) = (found, self.announcement.couple.as_mut())
            && found.accessible_object == *object
            && !found.is_window
        {
            *pane = found.pane;
        }
    }

    // A new child may first speak after the mirror query.
    pub(super) fn remember_deferred_focus(&mut self) {
        let couple = self.window_and_object();
        self.remember_announcement(couple.as_ref());
    }

    // What was being said, was held by a pause or was asked for the previous focus.
    fn leave_previous_speech(&mut self) {
        self.leave_say_all();
        self.forget_held_speech();
        self.cancel_it_previous();
    }

    /// the new focus wins: anything pending from the previous one is discarded at every stage,
    /// without waiting.
    fn relevar_focus(&mut self, cause: u32) -> Result<(), Box<dyn Error>> {
        self.leave_previous_speech();
        self.open_count_focus();
        // the last focus wins: anything pending from the previous one is discarded at every stage
        let handoff = self.two_times.on_focus(cause);
        if handoff.there_was_pending {
            self.counters.seconds_discarded += 1;
        }
        self.discard_batch();
        self.move_echo_to_new_focus();
        self.revision_edit.discard_item();
        if self.retry.on_focus().is_some() {
            self.counters.pending_replaced += 1;
        }
        self.announcement.unsaid.leave_windows(|_| false);
        self.announcement.unsaid.leave(Scope::UnknownFocus);
        self.voice.cut_off()?;
        Ok(())
    }

    /// opens the announcement of a new cause, whether from a focus or a state change: measures the
    /// core lag, marks the arrival, cuts the previous one and arms the first frame's notice.
    /// returns the cause and whether the loop arrived overloaded.
    pub(super) fn open_announcement(
        &mut self,
        delivered_value: u64,
        filtered: u64,
        received_bus: Option<Instant>,
    ) -> Result<(u32, bool), Box<dyn Error>> {
        // core lag: from when the bus received the event until it is processed here
        let observed_lag = received_bus.map(|hour| Instant::now().saturating_duration_since(hour));
        let overload = observed_lag.is_some_and(is_overload);
        // the cause is that of the key that provoked the event, if there was one; otherwise a new
        // one
        let cause = self.origin_state.of_source(delivered_value);
        self.note_wake(cause, observed_lag);
        self.restart_waits();
        self.frame_state.disarm();
        self.last_order = Instant::now();
        self.mark_arrival(cause, delivered_value, filtered);
        // before the cut: from here on, a late key finds its answer open
        self.origin_state.open_answer(self.indicator.now_ns());
        self.relevar_focus(cause)?;
        // after the cut: the callback that sees this cause already sees the new generation
        self.frame_state.assemble(cause);
        self.indicator.stamp(Stage::Decision, cause);
        Ok((cause, overload))
    }

    /// Whether a change came with the last focus, or with the letter that was last said: no later
    /// key is behind it, so it goes after them.
    pub(super) fn follows_last_answer(&mut self, delivered_value: u64) -> bool {
        let answered_ns = self.announcement.answered_ns;
        self.origin_state.follows(answered_ns, delivered_value)
    }

    /// Adds the phrase after the name of the focus that brought it; `false` if it did not fit.
    pub(super) fn add_to_focus(&mut self) -> Result<bool, Box<dyn Error>> {
        self.origin_state.open_answer(self.indicator.now_ns());
        // the first sound still belongs to the name
        let waiting = self.waiting_pcm;
        let added = !self.phrase.is_empty() && self.enqueue_change_focus()?;
        self.waiting_pcm = waiting.or(self.waiting_pcm);
        Ok(added)
    }

    pub(super) fn speak(
        &mut self,
        delivered_value: u64,
        filtered: u64,
        received_bus: Option<Instant>,
    ) -> Result<(), Box<dyn Error>> {
        self.voice.silence.sleeping = self.commands.sleeping_apps.contains(self.bus.as_str());
        if self.voice.silence.sleeping {
            // nothing of the application before may sound when the user comes back to it
            self.leave_previous_speech();
            self.discard_batch();
            self.revision_edit.discard_item();
            self.retry.on_focus();
            self.voice.cut_off()?;
            return Ok(());
        }
        let focuses = self.counters.focuses;
        self.speak_awake_focus(delivered_value, filtered, received_bus)?;
        // what the new focus wrote in the same batch
        if self.counters.focuses != focuses {
            self.save_echo_inserted();
        }
        Ok(())
    }

    // Leave the focus before for one that cannot be named. Its application may sleep or not.
    pub(super) fn meet_unreadable_focus(&mut self) -> Result<bool, Box<dyn Error>> {
        self.counters.references_recortadas += 1;
        self.voice.silence.sleeping = self.commands.sleeping_apps.contains(self.bus.as_str());
        self.leave_previous_speech();
        self.discard_batch();
        self.revision_edit.discard_item();
        self.retry.on_focus();
        // the user hears where they are again if the focus comes back to the object before
        self.announcement.stale = true;
        self.voice.cut_off()?;
        if self.voice.silence.sleeping {
            return Ok(false);
        }
        let notice = CommandNotice::UnknownFocus.text(self.voice.language());
        self.queue_notice(Scope::UnknownFocus, notice)?;
        Ok(false)
    }

    // Note what the user knows of the focus by now.
    fn remember_said_focus(&mut self, couple: Option<&FocusAnnounced>, annotated: bool) {
        // only a real announcement counts for not repeating it: a focus with no phrase (no name and
        // no role) does not change what the user last heard
        if annotated {
            self.remember_announcement(couple);
        }
        // what has already been said of the object: state changes are announced against this
        if let Some(couple) = couple.filter(|couple| !couple.is_window) {
            self.remember_states_sayings(couple.accessible_object);
        }
        self.remember_token_of_focus();
    }

    // Announce a focus only when the application is awake.
    fn speak_awake_focus(
        &mut self,
        delivered_value: u64,
        filtered: u64,
        received_bus: Option<Instant>,
    ) -> Result<(), Box<dyn Error>> {
        self.leave_app_switcher();
        let couple = self.window_and_object();
        if self.skips_focus(couple.as_ref()) {
            return Ok(());
        }
        self.note_cut_announcement();
        self.counters.focuses = self.counters.focuses.saturating_add(1);
        let window = self.take_titled_window();
        let pane = couple.as_ref().map(|couple| couple.pane);
        let kept_keys = self.leave_paragraph(pane);
        let same_text = kept_keys.as_ref().is_some_and(|keys| keys.same_text);
        let (cause, overload) = self.open_announcement(delivered_value, filtered, received_bus)?;
        self.announcement.answered_ns = delivered_value;
        self.announcement.selection.meet_focus();
        let (said_name, said_role) = self.write_first_part(FirstPart {
            window: window.as_ref(),
            same_text,
        });
        self.indicator.stamp(Stage::FocusResolved, cause);
        // Only the context was said when the object itself still waits for its content.
        let spoken = self.say_first_part(cause)?;
        let annotated = (spoken || same_text) && (said_name || said_role);
        self.enter_paragraph(kept_keys);
        self.remember_said_focus(couple.as_ref(), annotated);
        self.pause_of_test();
        self.start_batch(
            cause,
            Said {
                parts: FocusParts {
                    name: said_name,
                    role: said_role,
                    hides_states: same_text,
                },
                annotated,
            },
            overload,
        );
        if !annotated {
            self.defer_titled_window(window);
        }
        self.advance_batch()
    }

    /// sends the first part to the voice. if the engine has no room, the phrase stays pending to be
    /// retried. returns whether the journal already has the phrase.
    pub(super) fn say_first_part(&mut self, cause: u32) -> Result<bool, Box<dyn Error>> {
        if self.phrase.is_empty() {
            self.counters.without_text += 1;
            return Ok(false);
        }
        self.voice.assign_cause(cause);
        match self.voice.say(self.phrase.as_str()) {
            Ok(()) => {
                self.indicator.stamp(Stage::OrderTOSpeech, cause);
                self.journal.note(cause, self.phrase.as_str());
                self.waiting_pcm = Some(cause);
                Ok(true)
            }
            Err(ErrorEngineSpeech::QueueFull) => {
                // the phrase is not lost: it stays pending and is retried when the queue frees up
                self.counters.rejections_queue += 1;
                self.retry
                    .reject(self.phrase.as_str(), cause, (false, false));
                Ok(false)
            }
            Err(ErrorEngineSpeech::TextLong | ErrorEngineSpeech::TextWithNul) => {
                self.counters.declined_items += 1;
                Ok(false)
            }
            Err(error) => Err(error.into()),
        }
    }
}

/// the focus wins: cancels the previous prewarm, window notice and cursor text.
impl super::ReaderLoop {
    pub(super) fn cancel_it_previous(&mut self) {
        self.olvidar_attributes_character();
        self.cancel_prewarmed_per_focus();
        self.cancel_window_per_focus();
        self.cancel_text_cursor();
        // A cell that comes late would be taken for one of the new focus.
        self.cancel_table_navigation();
        self.spoken_text.change_focus();
    }
}
