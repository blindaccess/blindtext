//! the announcement of state changes of the focused object (f17.004 to f17.044).
//!
//! when a state of the object that has focus changes —a space on a checkbox— the reader says it
//! with the same priority and the same cut as a focus. the decision of what to say belongs to
//! `domain::decide_change_state`; here only the batch's events are gathered, compared against
//! the states the last announcement was built with, and spoken. no reserves: the changed states fit
//! in a fixed array and the phrase goes into the loop's fixed buffer.

use crate::LoopError;
use std::fmt::Write as _;
use std::time::Instant;

use crate::applications::Batch;
use accessible_mirror::{navigation_target::ancestors_in, option_flags};
use domain::{
    Happening, ObjectId, ReferenceObject, Role, State, TextFixed, is_role_window, object_current,
};
use messages::{PresentationText, text_data_for_role_in};

use super::{MAXIMUM_ANCESTORS, ReaderLoop, WITHOUT_ANCESTOR};
use application_layer::{
    marks::Stage,
    queries::{EVENTS_PER_BATCH, EventBatch},
    spoken_states::SpokenStates,
    waiting_speech::Scope,
};

/// state changes of a batch handled at most: all of them may be of the focused object.
/// What is said of a window that leaves the others blocked.
const MODAL_BYTES: usize = 128;

const MAXIMUM_CHANGES: usize = EVENTS_PER_BATCH;

/// the states that changed in the object of `bus` and `path` in the batch, in presentation order,
/// and the time the bus received the last one. each state appears once: the batch already discarded
/// the events that a later one cancels.
fn states_changed(
    verification_batch: &Batch,
    bus: &str,
    path: &str,
    output_result: &mut [Option<State>; MAXIMUM_CHANGES],
) -> (usize, Option<Instant>) {
    let mut how_many = 0;
    let mut delivered_value = None;
    let object = ReferenceObject { sender: bus, path };
    for (event, hour) in verification_batch.told() {
        let Happening::State {
            state: current_status,
            ..
        } = event.what
        else {
            continue;
        };
        if event.source != object {
            continue;
        }
        if let Some(place) = output_result.get_mut(how_many) {
            *place = Some(current_status);
            how_many += 1;
            delivered_value = Some(hour);
        }
    }
    (how_many, delivered_value)
}

impl ReaderLoop {
    // Tell whether nobody knows any more the states of the object that has the focus.
    pub(super) fn focus_has_old_states(&self) -> bool {
        let mirror = self.desk.live.service_ref().mirror();
        self.focus_current()
            .and_then(|id| mirror.accessible_object(id))
            .is_some_and(|view| view.obsolete(option_flags::OBSOLETE_STATES))
    }

    /// remembers the states the focus announcement of `accessible_object` was built with, as the mirror has
    /// them now.
    pub(super) fn remember_spoken_states(&mut self, accessible_object: ObjectId) {
        let mirror = self.desk.live.service_ref().mirror();
        self.announcement.spoken = mirror
            .accessible_object(accessible_object)
            .map(|view| SpokenStates::new(accessible_object, view.states));
    }

    /// updates what was said with the states the mirror has for the focused object: the focus's
    /// second part says them all, so an earlier change is not announced afterward.
    pub(super) fn synchronize_spoken_states(&mut self) {
        let mirror = self.desk.live.service_ref().mirror();
        let Some(id) = mirror.id_of(self.desk.bus.as_str(), self.desk.path.as_str()) else {
            return;
        };
        self.remember_spoken_states(id);
    }

    /// Announces the changes of state of the focused object that the batch brought, if any. A new focus
    /// in the same batch has them already, so this is not called. A change that came with the focus, such
    /// as the selection of a list row, goes after the name instead of cutting it.
    pub(super) fn handle_states_of_the_batch(
        &mut self,
        delivered_value: u64,
    ) -> Result<(), LoopError> {
        if self.announcement.spoken.is_none() {
            return Ok(());
        }
        let with_focus = self.follows_last_answer(delivered_value);
        if with_focus && self.is_continuation_waiting() {
            // the name goes first, and what comes after it already has these states, but not the ones of
            // the window
            if let Some((label, _)) = self.modal_ancestor_change() {
                let mut told = TextFixed::<MODAL_BYTES>::new();
                append_state(&mut told, label);
                self.retry.parts.add_change(told.as_str());
            }
            return Ok(());
        }
        let mut changed_values = [None; MAXIMUM_CHANGES];
        let (how_many, hour) = states_changed(
            &self.events,
            self.desk.bus.as_str(),
            self.desk.path.as_str(),
            &mut changed_values,
        );
        let Some((invalidated, hour)) =
            self.prepare_states_batch(&changed_values[..how_many], hour)
        else {
            return Ok(());
        };
        let (cause, annotated) = if with_focus {
            let annotated = self.add_to_focus()?;
            // the question about the error does not say again that the value is wrong
            self.keep_change_of_state(annotated);
            (self.details.turns.current_cause(), annotated)
        } else {
            let filtered = self.desk.marker.now_ns();
            let (cause, _) = self.open_announcement(delivered_value, filtered, hour)?;
            self.desk.marker.stamp(Stage::FocusResolved, cause);
            (cause, self.say_first_part(cause)?)
        };
        if invalidated {
            self.discard_batch();
            self.start_batch_error(cause, annotated);
        }
        Ok(())
    }

    // Tell whether the first part of the focus waits for the voice, and its second part for its answers.
    fn is_continuation_waiting(&self) -> bool {
        self.retry.pending().is_some() && self.there_is_continuation_of_focus()
    }

    // Leave a change that found no room for later, while its object has the focus.
    fn keep_change_of_state(&mut self, is_told: bool) {
        let is_lost = !is_told && !self.desk.phrase.is_empty();
        if let Some(focus) = self.focus_current().filter(|_| is_lost) {
            self.keep_unsaid_notice(Scope::Object(focus), self.desk.phrase.clone().as_str());
        }
    }

    // Gathers the focus states and its window's modality.
    fn prepare_states_batch(
        &mut self,
        changed_values: &[Option<State>],
        received: Option<Instant>,
    ) -> Option<(bool, Option<Instant>)> {
        let modal = self.modal_ancestor_change();
        if changed_values.is_empty() && modal.is_none() {
            return None;
        }
        let invalidated = self.assemble_phrase_of_states(changed_values);
        if let Some((label, when)) = modal {
            if invalidated.is_none() {
                self.desk.phrase.clear();
            }
            append_state(&mut self.desk.phrase, label);
            return Some((invalidated.unwrap_or_default(), received.max(Some(when))));
        }
        invalidated.map(|invalidated| (invalidated, received))
    }

    /// Writes the changes' text into the buffer and returns whether the entry has just become
    /// invalid. With a pending focus continuation it updates the mirror without repeating its
    /// states.
    fn assemble_phrase_of_states(&mut self, changed_values: &[Option<State>]) -> Option<bool> {
        let in_progress = self.there_is_continuation_of_focus();
        let mirror = self.desk.live.service_ref().mirror();
        let id = mirror.id_of(self.desk.bus.as_str(), self.desk.path.as_str())?;
        let view = mirror.accessible_object(id)?;
        let spoken = self
            .announcement
            .spoken
            .as_mut()
            .filter(|spoken| spoken.is_of(id))?;
        if in_progress {
            *spoken = SpokenStates::new(id, view.states);
            return None;
        }
        let invalidated = spoken.becomes_invalid(changed_values, view.states);
        self.desk.phrase.clear();
        let (phrase, language) = (&mut self.desk.phrase, self.desk.language);
        spoken.follow(changed_values, (view.role, view.states), |data| {
            if let Some(text) = text_data_for_role_in(language, data, view.role) {
                append_state(phrase, text);
            }
        });
        (!self.desk.phrase.is_empty() || invalidated).then_some(invalidated)
    }

    // Announces the modality of the window that contains the focus.
    fn modal_ancestor_change(&self) -> Option<(PresentationText<'static>, Instant)> {
        let mirror = self.desk.live.service_ref().mirror();
        let mut changes = self.events.told().filter_map(|(event, when)| {
            (event.turns(State::Modal, true) && event.source.sender == self.desk.bus.as_str())
                .then_some((event.source.path, when))
        });
        let first = changes.next()?;
        let focused = self.focus_current()?;
        let mut ancestors = [WITHOUT_ANCESTOR; MAXIMUM_ANCESTORS];
        let count = ancestors_in(mirror, focused, &mut ancestors);
        let (_, when) = std::iter::once(first).chain(changes).find(|(path, _)| {
            mirror
                .id_of(self.desk.bus.as_str(), path)
                .filter(|id| ancestors[..count].contains(id))
                .and_then(|id| mirror.accessible_object(id))
                .is_some_and(|view| {
                    object_current(view.states)
                        && view.states.includes(State::Modal)
                        && (is_role_window(view.role)
                            || matches!(view.role, Role::Dialog | Role::Alert))
                })
        })?;
        let label = text_data_for_role_in(
            self.desk.language,
            domain::PresentationData::State(State::Modal),
            Role::Dialog,
        )?;
        Some((label, when))
    }
}

// Joins the states of one batch into the phrase.
fn append_state<const N: usize>(destination: &mut TextFixed<N>, label: PresentationText<'_>) {
    if !destination.is_empty() {
        let _ = destination.write_str(", ");
    }
    let _ = write!(destination, "{label}");
}
