//! the loop's focus batch: it is requested without waiting, advances on each pass, and its second
//! part is spoken only if the focus is still current. the last focus wins: a new focus cancels it.

mod deferred_window;
pub(super) mod web_metadata;

use std::error::Error;
use std::fmt::Write as _;
use std::time::Instant;

use domain::{
    AccessibleObject, CAPACITY_SEGMENTS, SegmentsPresentation, State, TextFixed, object_current,
};
use infrastructure_atspi::mirror::table::option_flags;
use infrastructure_atspi::service::{BatchFocus, ResultBatch, ServiceMirror, StateBatchFocus};
use infrastructure_speech::ErrorEngineSpeech;
use messages::language::SessionLanguage;
use messages::speak_focus::{FocusParts, write_focus_continuation, write_level_tree};
use messages::web::append_spelling_word;

use super::pane::PendingWindow;
use super::relations::RelationsSpoken;
use super::reservations::measure;
use super::{CAPACITY_TEXT, ReaderLoop};
use crate::screen_reader::continuation_stages::StageContinuation;
use crate::screen_reader::overload::omit_second_time;
use crate::screen_reader::stages::Stage;

/// what the first part of a focus already said, so as not to repeat it in the second.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct Said {
    pub parts: FocusParts,
    /// the journal already has the phrase for this cause.
    pub annotated: bool,
}

/// a focus batch in progress and what must be remembered to say its second part.
pub(super) struct PendingBatch {
    /// the generation of the focus that requested it.
    cause: u32,
    batch: BatchFocus,
    /// what the first part already said.
    declared_value: Said,
    /// the loop arrived late to this focus: its second part is low priority and is skipped.
    overload: bool,
    querying_relations: bool,
    only_error: bool,
    /// The new window of a control that was not in the mirror yet, with its title.
    window: Option<PendingWindow>,
}

impl ReaderLoop {
    /// Takes a free batch with its storage, or a new one if the service cannot restart it.
    pub(super) fn take_batch(&mut self, bus: &str, file_path: &str) -> Option<BatchFocus> {
        let service = self.live.service();
        if let Some(mut batch) = self.batch_free.take()
            && service
                .restart_batch_focus(&mut batch, bus, file_path)
                .is_ok()
        {
            return Some(batch);
        }
        service.start_batch_focus(bus, file_path).ok()
    }

    /// Asks for the focus batch of an object without waiting: the first part has already gone out.
    pub(super) fn start_batch(&mut self, cause: u32, declared_value: Said, overload: bool) {
        self.doubt_early_attributes();
        let bus = self.bus;
        let file_path = self.file_path;
        let Some(batch) = self.take_batch(bus.as_str(), file_path.as_str()) else {
            self.counters.batches_failed += 1;
            self.two_times.batch_discarded();
            self.note_unanswered_focus(declared_value.annotated);
            return;
        };
        self.counters.batches_started += 1;
        self.two_times.batch_started(cause);
        self.batch = Some(PendingBatch {
            cause,
            batch,
            declared_value,
            overload,
            querying_relations: false,
            only_error: false,
            window: None,
        });
    }

    pub(super) fn there_is_continuation_of_focus(&self) -> bool {
        self.batch.as_ref().is_some_and(|batch| !batch.only_error)
    }

    /// Queries the error of the focus that has just become invalid.
    pub(super) fn start_batch_error(&mut self, cause: u32, annotated: bool) {
        self.start_batch(
            cause,
            Said {
                parts: FocusParts::BOTH,
                annotated,
            },
            false,
        );
        if let Some(batch) = &mut self.batch {
            batch.only_error = true;
        }
    }

    /// Advances the pending batch without blocking, and says the second part if its focus is still
    /// current.
    pub(super) fn advance_batch(&mut self) -> Result<(), Box<dyn Error>> {
        let Some(mut pending) = self.batch.take() else {
            return Ok(());
        };
        if pending.querying_relations {
            if self.announcement.relations.move_ahead(self.live.service()) {
                return self.finish_batch(pending);
            }
            self.batch = Some(pending);
            return Ok(());
        }
        match self.live.service().advance_batch_focus(&mut pending.batch) {
            Ok(StateBatchFocus::InProgress) => self.batch = Some(pending),
            Ok(StateBatchFocus::Completed(outcome)) => {
                let round_trips = u32::try_from(outcome.round_trips).unwrap_or(u32::MAX);
                self.counters.round_trips = self.counters.round_trips.saturating_add(round_trips);
                let accessible_label = self.live.service_ref().label_of(self.bus.as_str());
                self.counters.hits.count_items(accessible_label, &outcome);
                if !pending.only_error && self.lacks_the_focus(&outcome) {
                    self.note_unanswered_focus(pending.declared_value.annotated);
                }
                self.start_relations(pending)?;
            }
            Err(_) => {
                self.counters.batches_failed += 1;
                self.two_times.batch_discarded();
                if !pending.only_error {
                    self.note_unanswered_focus(pending.declared_value.annotated);
                }
                self.batch_free = Some(pending.batch);
            }
        }
        Ok(())
    }

    // Tell whether the focus is still to be asked. Without a card there is nothing to say, although
    // every question had its answer.
    fn lacks_the_focus(&self, outcome: &ResultBatch) -> bool {
        outcome.deadline_elapsed || outcome.too_deep || self.focus_has_no_card()
    }

    fn start_relations(&mut self, mut pending: PendingBatch) -> Result<(), Box<dyn Error>> {
        self.announcement.relations.clean_up();
        if !omit_second_time(pending.overload, pending.declared_value.annotated) {
            self.announcement.relations.launch(
                self.live.service(),
                self.bus.as_str(),
                self.file_path.as_str(),
                pending.only_error,
            );
        }
        if self.announcement.relations.finished_operations() {
            return self.finish_batch(pending);
        }
        pending.querying_relations = true;
        self.batch = Some(pending);
        Ok(())
    }

    fn finish_batch(&mut self, mut pending: PendingBatch) -> Result<(), Box<dyn Error>> {
        self.synchronize_states_sayings();
        self.meet_focus(&mut pending);
        pending.declared_value.parts.hides_states |= self.focus_has_old_states();
        self.correct_remembered_window();
        if !pending.only_error && self.announcement.index_card.without_changes() {
            self.remember_token_of_focus();
        }
        if self.two_times.second_time(pending.cause) {
            self.say_second_time(&pending)?;
        } else {
            self.counters.seconds_discarded += 1;
        }
        self.ask_early_selection();
        self.batch_free = Some(pending.batch);
        self.leave_empty_panel()
    }

    /// says what the batch added to the mirror, right after the first part and without cutting it.
    fn say_second_time(&mut self, pending: &PendingBatch) -> Result<(), Box<dyn Error>> {
        // With overload the second part is not said, unless it is the only announcement of the
        // focus.
        if omit_second_time(pending.overload, pending.declared_value.annotated) {
            self.counters.discarded_overload += 1;
            return Ok(());
        }
        // if the first part still waits for room, the buffer keeps its text: the second waits.
        if self.retry.pending().is_some() {
            self.counters.seconds_discarded += 1;
            return Ok(());
        }
        let (outcome, reservations) = measure(|| self.say_continuation(pending));
        self.note_reservations_second(reservations);
        outcome
    }

    // Tell whether the focus is known by now and is not an interim panel.
    fn has_control_to_continue(&self) -> bool {
        let service = self.live.service_ref();
        let bus = self.bus.as_str();
        object_of_mirror(service, bus, self.file_path.as_str())
            .is_some_and(|object| !super::overview::is_focus_placeholder(service, bus, &object))
    }

    /// Assembles the continuation. Returns if a relation gave text, or `None` if it is empty.
    fn assemble_continuation(&mut self, pending: &PendingBatch) -> Option<bool> {
        self.phrase.clear();
        // An interim panel says nothing, and leaves its window for the control that comes after it.
        if !self.has_control_to_continue() {
            return None;
        }
        if !pending.only_error && !pending.declared_value.annotated {
            self.write_deferred_window(pending.window.as_ref());
        }
        let (service, language) = (self.live.service_ref(), self.voice.language());
        self.announcement.relations.leave_private(service, language);
        let bus = self.bus.as_str();
        let mut accessible_object = object_of_mirror(service, bus, self.file_path.as_str())?;
        if pending.only_error {
            self.phrase.clear();
            let error = self
                .announcement
                .relations
                .finish_work(&mut accessible_object)?;
            let _ = self.phrase.write_str(error);
            return Some(true);
        }
        let continuation = write_continuation_related(
            &self.announcement.relations,
            &mut self.phrase,
            pending,
            accessible_object,
            self.voice.language(),
        );
        let metadata = web_metadata::append(
            &mut self.phrase,
            service.mirror(),
            accessible_object.id,
            self.voice.language(),
        );
        let word = self.announcement.relations.typo().filter(|_| !metadata);
        if let Some(word) = word {
            append_spelling_word(&mut self.phrase, self.voice.language(), word);
        }
        if metadata || word.is_some() {
            Some(true)
        } else {
            continuation
        }
    }

    /// Assembles the second part and queues it without cutting the first.
    fn say_continuation(&mut self, pending: &PendingBatch) -> Result<(), Box<dyn Error>> {
        let Some(there_is_relation) = self.assemble_continuation(pending) else {
            // Nothing was said of this focus, so it is asked again and then the user is told.
            let is_mute = !pending.only_error && !pending.declared_value.annotated;
            if is_mute && self.has_control_to_continue() && self.focus_is_unknown() {
                self.note_unanswered_focus(false);
            }
            return Ok(());
        };
        self.voice.assign_cause(pending.cause);
        if !pending.declared_value.annotated {
            // nothing sounded before: a late key finds its answer here
            self.origin_state.open_answer(self.indicator.now_ns());
        }
        match self.voice.keep_going(self.phrase.as_str()) {
            Ok(()) => self.note_continuation(pending, there_is_relation),
            Err(ErrorEngineSpeech::QueueFull) => {
                // the second part is not lost: it stays pending and is retried.
                self.counters.rejections_queue += 1;
                let phrase = self.phrase.as_str();
                self.retry.reject(
                    phrase,
                    pending.cause,
                    (true, pending.declared_value.annotated),
                );
            }
            Err(ErrorEngineSpeech::TextLong | ErrorEngineSpeech::TextWithNul) => {
                self.counters.declined_items += 1;
            }
            Err(error) => return Err(error.into()),
        }
        Ok(())
    }

    // Note what the voice took. Without a first part, this is what the user hears of the focus.
    fn note_continuation(&mut self, pending: &PendingBatch, there_is_relation: bool) {
        self.counters.seconds_sayings += 1;
        self.mark_second_said();
        self.waiting_continuation = Some((pending.cause, self.voice.last_order()));
        self.continuation_per_mark = false;
        self.indicator
            .mark_number(StageContinuation::Enqueued.number(), pending.cause);
        let is_first = !pending.declared_value.annotated;
        if there_is_relation || is_first {
            self.journal.note(pending.cause, self.phrase.as_str());
        }
        if is_first {
            if !pending.only_error {
                self.remember_deferred_focus();
            }
            self.indicator.stamp(Stage::OrderTOSpeech, pending.cause);
            self.waiting_pcm = Some(pending.cause);
            self.last_order = Instant::now();
        }
    }

    /// cancels the pending batch: its second part no longer applies.
    pub(super) fn discard_batch(&mut self) {
        let Some(mut pending) = self.batch.take() else {
            return;
        };
        self.counters.batches_cancelled += 1;
        self.announcement.relations.cancel(self.live.service());
        self.announcement.relations.clean_up();
        self.live.service().cancel_batch_focus(&mut pending.batch);
        self.two_times.batch_discarded();
        self.batch_free = Some(pending.batch);
    }
}

/// the focused object as the mirror sees it. the size of the position group comes from the number
/// of children the mirror knows of the parent.
pub(super) fn object_of_mirror<'a>(
    service: &'a ServiceMirror,
    bus: &str,
    file_path: &str,
) -> Option<AccessibleObject<'a>> {
    let mirror = service.mirror();
    let view = mirror
        .id_de(bus, file_path)
        .and_then(|id| mirror.accessible_object(id))?;
    if !object_current(view.states)
        || (view.states.includes(State::Transient) && view.obsolete(option_flags::OBSOLETE_STATES))
    {
        return None;
    }
    let mut accessible_object = view.as_domain();
    accessible_object.size_of_group = view
        .parent_node
        .and_then(|id| mirror.accessible_object(id))
        .and_then(|parent_node| parent_node.amount_children);
    Some(accessible_object)
}

fn write_continuation_related<'a>(
    relations: &'a RelationsSpoken,
    phrase: &mut TextFixed<CAPACITY_TEXT>,
    pending: &PendingBatch,
    mut accessible_object: AccessibleObject<'a>,
    language: SessionLanguage,
) -> Option<bool> {
    let name_own = accessible_object.object_name;
    let description_own = accessible_object.details;
    let position_own = (
        accessible_object.index_in_parent,
        accessible_object.size_of_group,
    );
    let error = relations.finish_work(&mut accessible_object);
    let segment_collection =
        SegmentsPresentation::<CAPACITY_SEGMENTS>::populate(&[], accessible_object);
    let written = write_focus_continuation(
        phrase,
        &segment_collection,
        accessible_object,
        pending.declared_value.parts,
        language,
    );
    if let Some(error) = error {
        if !phrase.is_empty() {
            let _ = phrase.write_str(", ");
        }
        let _ = phrase.write_str(error);
    }
    let tier = relations.tier(accessible_object.id);
    if let Some(tier) = tier {
        let _ = write_level_tree(phrase, tier, language);
    }
    // The fixed buffer never returns an error.
    let there_is_relation = (accessible_object.object_name != name_own
        && !pending.declared_value.parts.name)
        || accessible_object.details != description_own
        || (
            accessible_object.index_in_parent,
            accessible_object.size_of_group,
        ) != position_own
        || error.is_some()
        || tier.is_some();
    (written.is_ok() && !phrase.is_empty()).then_some(there_is_relation)
}
