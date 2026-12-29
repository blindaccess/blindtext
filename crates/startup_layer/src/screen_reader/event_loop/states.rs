//! the announcement of state changes of the focused object (f17.004 to f17.044).
//!
//! when a state of the object that has focus changes —a space on a checkbox— the reader says it
//! with the same priority and the same cut as a focus. the decision of what to say belongs to
//! `domain::decide_change_state`; here only the batch's events are gathered, compared against
//! the states the last announcement was built with, and spoken. no reserves: the changed states fit
//! in a fixed array and the phrase goes into the loop's fixed buffer.

use std::error::Error;
use std::fmt::Write as _;
use std::time::Instant;

use domain::{
    ObjectId, Role, State, StateSet, TextFixed, decide_change_state, is_role_window,
    object_current, remember_state,
};
use infrastructure_atspi::batch_events::BatchEvents;
use infrastructure_atspi::mirror::table::option_flags;
use infrastructure_atspi::navigation_target::ancestors_in;
use infrastructure_atspi::states::{state_of_value, value_of_detail};
use messages::{PresentationText, text_data_for_role_in};

use super::{MAXIMUM_ANCESTORS, ReaderLoop, WITHOUT_ANCESTOR};
use crate::screen_reader::stages::Stage;
use application_layer::waiting_speech::Scope;

/// state changes of a batch handled at most; the extra ones are left.
const MAXIMUM_CHANGES: usize = 16;

/// the states the last focus announcement was built with, and which object they belong to.
#[derive(Clone, Copy, Debug)]
pub(super) struct SpokenStates {
    accessible_object: ObjectId,
    states: StateSet,
}

/// the states that changed in the object of `bus` and `file_path` in the batch, in presentation order,
/// and the time the bus received the last one. each state appears once: the batch already discarded
/// the events that a later one cancels.
fn states_changed(
    verification_batch: &BatchEvents,
    bus: &str,
    file_path: &str,
    output_result: &mut [Option<State>; MAXIMUM_CHANGES],
) -> (usize, Option<Instant>) {
    let mut how_many = 0;
    let mut delivered_value = None;
    for (input_event, _, hour) in verification_batch.displayable_with_time() {
        if input_event.class_kind != "Object"
            || input_event.value_type != "StateChanged"
            || input_event.accessible_object.sender != bus
            || input_event.accessible_object.file_path != file_path
        {
            continue;
        }
        let Some(current_status) = value_of_detail(input_event.detail).and_then(state_of_value)
        else {
            continue;
        };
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
        let mirror = self.live.service_ref().mirror();
        self.focus_current()
            .and_then(|id| mirror.accessible_object(id))
            .is_some_and(|view| view.obsolete(option_flags::OBSOLETE_STATES))
    }

    /// remembers the states the focus announcement of `accessible_object` was built with, as the mirror has
    /// them now.
    pub(super) fn remember_spoken_states(&mut self, accessible_object: ObjectId) {
        let mirror = self.live.service_ref().mirror();
        self.announcement.spoken =
            mirror
                .accessible_object(accessible_object)
                .map(|view| SpokenStates {
                    accessible_object,
                    states: view.states,
                });
    }

    /// updates what was said with the states the mirror has for the focused object: the focus's
    /// second part says them all, so an earlier change is not announced afterward.
    pub(super) fn synchronize_spoken_states(&mut self) {
        let mirror = self.live.service_ref().mirror();
        let Some(id) = mirror.id_of(self.bus.as_str(), self.file_path.as_str()) else {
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
    ) -> Result<(), Box<dyn Error>> {
        if self.announcement.spoken.is_none() {
            return Ok(());
        }
        let with_focus = self.follows_last_answer(delivered_value);
        if with_focus && self.retry.pending().is_some() {
            // the buffer still holds the name, which goes first
            return Ok(());
        }
        let mut changed_values = [None; MAXIMUM_CHANGES];
        let (how_many, hour) = states_changed(
            &self.verification_batch,
            self.bus.as_str(),
            self.file_path.as_str(),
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
            let filtered = self.indicator.now_ns();
            let (cause, _) = self.open_announcement(delivered_value, filtered, hour)?;
            self.indicator.stamp(Stage::FocusResolved, cause);
            (cause, self.say_first_part(cause)?)
        };
        if invalidated {
            self.discard_batch();
            self.start_batch_error(cause, annotated);
        }
        Ok(())
    }

    // Leave a change that found no room for later, while its object has the focus.
    fn keep_change_of_state(&mut self, is_told: bool) {
        let is_lost = !is_told && !self.phrase.is_empty();
        if let Some(focus) = self.focus_current().filter(|_| is_lost) {
            self.keep_unsaid_notice(Scope::Object(focus), self.phrase.clone().as_str());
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
                self.phrase.clear();
            }
            append_state(&mut self.phrase, label);
            return Some((invalidated.unwrap_or_default(), received.max(Some(when))));
        }
        invalidated.map(|invalidated| (invalidated, received))
    }

    /// Writes the changes' text into the buffer and returns whether the entry has just become
    /// invalid. With a pending focus continuation it updates the mirror without repeating its
    /// states.
    fn assemble_phrase_of_states(&mut self, changed_values: &[Option<State>]) -> Option<bool> {
        let in_progress = self.there_is_continuation_of_focus();
        let mirror = self.live.service_ref().mirror();
        let id = mirror.id_of(self.bus.as_str(), self.file_path.as_str())?;
        let view = mirror.accessible_object(id)?;
        let spoken = self
            .announcement
            .spoken
            .as_mut()
            .filter(|spoken| spoken.accessible_object == id)?;
        if in_progress {
            spoken.states = view.states;
            return None;
        }
        let invalidated = changed_values.contains(&Some(State::InputInvalidates))
            && !spoken.states.includes(State::InputInvalidates)
            && view.states.includes(State::InputInvalidates);
        self.phrase.clear();
        let declared_value = spoken.states;
        for &current_status in changed_values.iter().flatten() {
            let data_record =
                decide_change_state(view.role, declared_value, view.states, current_status);
            spoken.states = remember_state(spoken.states, view.states, current_status);
            let Some(spoken_text) = data_record.and_then(|data_record| {
                text_data_for_role_in(self.voice.language(), data_record, view.role)
            }) else {
                continue;
            };
            append_state(&mut self.phrase, spoken_text);
        }
        (!self.phrase.is_empty() || invalidated).then_some(invalidated)
    }

    // Announces the modality of the window that contains the focus.
    fn modal_ancestor_change(&self) -> Option<(PresentationText<'static>, Instant)> {
        let mirror = self.live.service_ref().mirror();
        let mut changes =
            self.verification_batch
                .displayable_with_time()
                .filter_map(|(event, _, when)| {
                    (event.class_kind == "Object"
                        && event.value_type == "StateChanged"
                        && event.detail == "modal"
                        && event.data1 == 1
                        && event.accessible_object.sender == self.bus.as_str())
                    .then_some((event.accessible_object.file_path, when))
                });
        let first = changes.next()?;
        let focused = self.focus_current()?;
        let mut ancestors = [WITHOUT_ANCESTOR; MAXIMUM_ANCESTORS];
        let count = ancestors_in(mirror, focused, &mut ancestors);
        let (_, when) = std::iter::once(first).chain(changes).find(|(path, _)| {
            mirror
                .id_of(self.bus.as_str(), path)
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
            self.voice.language(),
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
