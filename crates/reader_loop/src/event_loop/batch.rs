//! the loop's focus batch: it is requested without waiting, advances on each pass, and its second
//! part is spoken only if the focus is still current. the last focus wins: a new focus cancels it.

mod continuation;
mod deferred_window;

use crate::LoopError;
use std::fmt::Write as _;
use std::time::Instant;

use crate::applications::BatchFocus;
use application_layer::known_objects::web_metadata::append as append_metadata;
use messages::speak_focus::FocusParts;
use messages::web::append_spelling_word;

use super::ReaderLoop;
use super::reservations::measure;
use application_layer::{
    SpeechRefusal,
    known_objects::text_field::current_object,
    marks::{Stage, StageContinuation},
    overload::omit_second_time,
    pending_phrase::Pending,
    pending_phrase::PendingPart,
    queries::{CardQueries, ResultBatch, StateBatchFocus},
    window_notice::ActivatedWindow,
};
use continuation::write_continuation_related;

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
    pub(super) batch: BatchFocus,
    /// what the first part already said.
    declared_value: Said,
    /// the loop arrived late to this focus: its second part is low priority and is skipped.
    overload: bool,
    querying_relations: bool,
    only_error: bool,
    /// The new window of a control that was not in the mirror yet, with its title.
    window: Option<ActivatedWindow>,
}

impl ReaderLoop {
    /// Takes a free batch with its storage, or a new one if the service cannot restart it.
    pub(super) fn take_batch(&mut self, bus: &str, path: &str) -> Option<BatchFocus> {
        let service = self.desk.live.service();
        if let Some(mut batch) = self.details.free.take()
            && service.restart_batch_focus(&mut batch, bus, path).is_ok()
        {
            return Some(batch);
        }
        service.start_batch_focus(bus, path).ok()
    }

    /// Asks for the focus batch of an object without waiting: the first part has already gone out.
    pub(super) fn start_batch(&mut self, cause: u32, declared_value: Said, overload: bool) {
        self.doubt_early_attributes();
        let bus = self.desk.bus;
        let path = self.desk.path;
        let Some(batch) = self.take_batch(bus.as_str(), path.as_str()) else {
            self.counters.batches_failed += 1;
            self.details.turns.batch_discarded();
            self.note_unanswered_focus(declared_value.annotated);
            return;
        };
        self.counters.batches_started += 1;
        self.details.turns.batch_started(cause);
        self.details.pending = Some(PendingBatch {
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
        self.details
            .pending
            .as_ref()
            .is_some_and(|batch| !batch.only_error)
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
        if let Some(batch) = &mut self.details.pending {
            batch.only_error = true;
        }
    }

    /// Advances the pending batch without blocking, and says the second part if its focus is still
    /// current.
    pub(super) fn advance_batch(&mut self) -> Result<(), LoopError> {
        let Some(mut pending) = self.details.pending.take() else {
            return Ok(());
        };
        if pending.querying_relations {
            if self
                .announcement
                .relations
                .move_ahead(self.desk.live.service())
            {
                return self.finish_batch(pending);
            }
            self.details.pending = Some(pending);
            return Ok(());
        }
        match self
            .desk
            .live
            .service()
            .advance_batch_focus(&mut pending.batch)
        {
            Ok(StateBatchFocus::InProgress) => self.details.pending = Some(pending),
            Ok(StateBatchFocus::Completed(outcome)) => {
                let round_trips = u32::try_from(outcome.round_trips).unwrap_or(u32::MAX);
                self.counters.round_trips = self.counters.round_trips.saturating_add(round_trips);
                let accessible_label = self
                    .desk
                    .live
                    .service_ref()
                    .label_of(self.desk.bus.as_str());
                self.counters.hits.count_items(accessible_label, &outcome);
                if !pending.only_error && self.lacks_the_focus(&outcome) {
                    self.note_unanswered_focus(pending.declared_value.annotated);
                }
                self.start_relations(pending)?;
            }
            Err(_) => {
                self.counters.batches_failed += 1;
                self.details.turns.batch_discarded();
                if !pending.only_error {
                    self.note_unanswered_focus(pending.declared_value.annotated);
                }
                self.details.free = Some(pending.batch);
            }
        }
        Ok(())
    }

    // Tell whether the focus is still to be asked. Without a card there is nothing to say, although
    // every question had its answer.
    fn lacks_the_focus(&self, outcome: &ResultBatch) -> bool {
        outcome.deadline_elapsed || outcome.too_deep || self.focus_has_no_card()
    }

    fn start_relations(&mut self, mut pending: PendingBatch) -> Result<(), LoopError> {
        self.announcement.relations.clean_up();
        if !omit_second_time(pending.overload, pending.declared_value.annotated) {
            self.announcement.relations.launch(
                self.desk.live.service(),
                self.desk.bus.as_str(),
                self.desk.path.as_str(),
                pending.only_error,
            );
        }
        if self.announcement.relations.finished_operations() {
            return self.finish_batch(pending);
        }
        pending.querying_relations = true;
        self.details.pending = Some(pending);
        Ok(())
    }

    fn finish_batch(&mut self, mut pending: PendingBatch) -> Result<(), LoopError> {
        self.synchronize_spoken_states();
        self.meet_focus(&mut pending);
        pending.declared_value.parts.hides_states |= self.focus_has_old_states();
        self.correct_remembered_window();
        // what waits for the voice will be heard, and it is not said twice
        let waits = |first: Pending| first.cause() == pending.cause;
        pending.declared_value.annotated |= self.retry.pending().is_some_and(waits);
        if !pending.only_error && self.announcement.index_card.without_changes() {
            self.confirm_token_of_focus(pending.declared_value.parts.name);
        }
        if self.details.turns.second_time(pending.cause) {
            self.say_second_time(&pending)?;
        } else {
            self.counters.seconds_discarded += 1;
        }
        self.ask_early_selection();
        self.details.free = Some(pending.batch);
        self.leave_empty_panel()
    }

    /// says what the batch added to the mirror, right after the first part and without cutting it.
    fn say_second_time(&mut self, pending: &PendingBatch) -> Result<(), LoopError> {
        // With overload the second part is not said, unless it is the only announcement of the
        // focus.
        if omit_second_time(pending.overload, pending.declared_value.annotated) {
            self.counters.discarded_overload += 1;
            return Ok(());
        }
        if let Some(waiting) = self.retry.pending() {
            self.wait_behind_first(waiting.cause() == pending.cause, pending);
            return Ok(());
        }
        let (outcome, reservations) = measure(|| self.say_continuation(pending));
        self.note_reservations_second(reservations);
        outcome
    }

    // The first part still waits for room in the voice, so the second one goes behind it.
    fn wait_behind_first(&mut self, is_same_focus: bool, pending: &PendingBatch) {
        if is_same_focus && self.assemble_continuation(pending).is_some() {
            self.retry.parts.add_continuation(self.desk.phrase.as_str());
        } else {
            self.counters.seconds_discarded += 1;
        }
    }

    // Tell whether the focus is known by now and is not an interim panel.
    fn has_control_to_continue(&self) -> bool {
        if self.is_descendant_elsewhere() {
            return false;
        }
        let service = self.desk.live.service_ref();
        let bus = self.desk.bus.as_str();
        current_object(service.mirror(), bus, self.desk.path.as_str())
            .is_some_and(|object| !super::overview::is_focus_placeholder(service, bus, &object))
    }

    /// Assembles the continuation. Returns if a relation gave text, or `None` if it is empty.
    fn assemble_continuation(&mut self, pending: &PendingBatch) -> Option<bool> {
        self.desk.phrase.clear();
        // An interim panel says nothing, and leaves its window for the control that comes after it.
        if !self.has_control_to_continue() {
            return None;
        }
        if !pending.only_error && !pending.declared_value.annotated {
            self.write_deferred_window(pending.window.as_ref());
        }
        let (service, language) = (self.desk.live.service_ref(), self.desk.language);
        self.announcement.relations.leave_private(service, language);
        let bus = self.desk.bus.as_str();
        let mut accessible_object = current_object(service.mirror(), bus, self.desk.path.as_str())?;
        if pending.only_error {
            self.desk.phrase.clear();
            let error = self
                .announcement
                .relations
                .finish_work(&mut accessible_object)?;
            let _ = self.desk.phrase.write_str(error);
            return Some(true);
        }
        let continuation = write_continuation_related(
            &self.announcement.relations,
            &mut self.desk.phrase,
            pending,
            accessible_object,
            self.desk.language,
        );
        let metadata = append_metadata(
            &mut self.desk.phrase,
            service.mirror(),
            accessible_object.id,
            self.desk.language,
        );
        let word = self.announcement.relations.typo().filter(|_| !metadata);
        if let Some(word) = word {
            append_spelling_word(&mut self.desk.phrase, self.desk.language, word);
        }
        if metadata || word.is_some() {
            Some(true)
        } else {
            continuation
        }
    }

    /// Assembles the second part and queues it without cutting the first.
    fn say_continuation(&mut self, pending: &PendingBatch) -> Result<(), LoopError> {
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
            self.desk.causes.open_answer(self.desk.marker.now_ns());
        }
        match self.voice.keep_going(self.desk.phrase.as_str()) {
            Ok(()) => self.note_continuation(pending, there_is_relation),
            Err(SpeechRefusal::NoRoom) => self.keep_continuation(pending),
            Err(SpeechRefusal::Unsayable) => {
                self.counters.declined_items += 1;
            }
            Err(error) => return Err(error.into()),
        }
        Ok(())
    }

    // The second part that had no room is not lost: it stays pending and is retried.
    fn keep_continuation(&mut self, pending: &PendingBatch) {
        self.counters.rejections_queue += 1;
        let annotated = pending.declared_value.annotated;
        let phrase = self.desk.phrase.as_str();
        self.retry.reject(phrase, pending.cause, (true, annotated));
        self.retry.parts.mark(PendingPart::Related);
        if !pending.only_error && !annotated {
            self.retry.mark_focus();
        }
    }

    // The voice took the second part of a focus, at once or after waiting for its room.
    pub(super) fn note_second_taken(&mut self, cause: u32) {
        self.counters.seconds_said += 1;
        self.mark_second_said();
        self.awaited
            .await_continuation(cause, self.voice.last_order());
        self.desk
            .marker
            .mark_number(StageContinuation::Enqueued.number(), cause);
    }

    // Note what the voice took. Without a first part, this is what the user hears of the focus.
    fn note_continuation(&mut self, pending: &PendingBatch, there_is_relation: bool) {
        self.note_second_taken(pending.cause);
        let is_first = !pending.declared_value.annotated;
        if there_is_relation || is_first {
            self.journal.note(pending.cause, self.desk.phrase.as_str());
        }
        if is_first {
            if !pending.only_error {
                self.remember_deferred_focus();
            }
            self.desk.marker.stamp(Stage::OrderTOSpeech, pending.cause);
            self.awaited.await_first(pending.cause);
            self.awaited.note_order(Instant::now());
        }
    }
}
