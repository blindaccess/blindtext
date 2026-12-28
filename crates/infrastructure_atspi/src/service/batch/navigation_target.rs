//! Advances the focus batch without blocking, over the batch's fixed storage (f11.031).
//!
//! `advance_batch_focus` sends what fits, collects what there is and opens the next round, without
//! waiting. The blocking version only adds the wait. A batch is used again without reserving
//! memory.

use std::time::{Duration, Instant};

use infrastructure_dbus::{EndRequest, ErrorCable, MessageText};

use crate::batch::{ModeToken, Query, apply_response};
use crate::health::StateHealth;
use crate::mirror::{ErrorMirror, Mirror, Question};
use crate::session::ErrorSession;

use super::super::{ErrorService, HEIGHT_MAXIMUM, ROUNDS_MAXIMUM, ResultBatch, ServiceMirror};
use super::processing_round::{BatchFocus, RoundAdvanced, StateBatchFocus};
use super::requests::{RequestsRound, session_for};
use super::scheduling::{PlanOfRound, ends_here, known, plan_round, repeats_role};
use super::{CAPACITY_REFERENCE, PATIENT_TIMEOUT};

/// What is needed to apply a round's replies to the mirror.
struct DestinationRound<'a, 'e> {
    tasks: &'a [super::requests::Task],
    destinations: &'a [(usize, Query)],
    question: Question,
    mirror: &'e mut Mirror,
    draft: &'e mut Vec<u8>,
}

impl DestinationRound<'_, '_> {
    /// Applies to the mirror the reply of a request in the round.
    fn apply(
        &mut self,
        item_position: usize,
        end_point: EndRequest,
        correspondence: &Result<MessageText<'_>, ErrorCable>,
    ) {
        let (Some((item_index, search_query)), EndRequest::Response, Ok(correspondence)) = (
            self.destinations.get(item_position),
            end_point,
            correspondence,
        ) else {
            return;
        };
        let Some(task) = self.tasks.get(*item_index) else {
            return;
        };
        if let Ok(editor) = self.mirror.edit(task.bus(), task.file_path()) {
            let mut editor = editor.of_question(self.question);
            // A malformed reply leaves the data stale, and the batch continues.
            let _ = apply_response(*search_query, correspondence, &mut editor, self.draft);
        }
    }
}

impl ServiceMirror {
    /// Builds the focus batch of an object: role, states, attributes, relations, interfaces and its
    /// parents up to the window. Only what the mirror lacks or has stale is asked.
    ///
    /// The batch has a deadline. If it expires, the mirror keeps what arrived and the result says
    /// so; whoever presents uses what there is.
    ///
    /// # Errors
    /// The application is not registered, or the loop was closed.
    pub fn batch_focus(&mut self, bus: &str, file_path: &str) -> Result<ResultBatch, ErrorService> {
        let mut batch = self.start_batch_focus(bus, file_path)?;
        loop {
            match self.advance_batch_focus(&mut batch)? {
                StateBatchFocus::Completed(outcome) => return Ok(outcome),
                StateBatchFocus::InProgress => {
                    self.wait_batch_focus(&batch)?;
                }
            }
        }
    }

    /// Builds the focus batch for the object and sends the first round without waiting for replies.
    /// The batch advances with [`avanzar_lote_foco`](Self::advance_batch_focus), which does not
    /// block, and can be cancelled with [`cancelar_lote_foco`](Self::cancel_batch_focus).
    ///
    /// # Errors
    /// The application is not registered, or the first send failed.
    pub fn start_batch_focus(
        &mut self,
        bus: &str,
        file_path: &str,
    ) -> Result<BatchFocus, ErrorService> {
        let mut batch = BatchFocus::new_item();
        self.restart_batch_focus(&mut batch, bus, file_path)?;
        Ok(batch)
    }

    /// Leaves a used batch ready for another object, keeping its storage: does not reserve memory.
    /// It is the way to serve consecutive focuses without reserving per focus (f11.031).
    ///
    /// The first round is sent at once: the deadline runs from here, and it can expire before the
    /// next turn of a loop that sleeps. If it cannot be sent, the next advance reports it.
    ///
    /// # Errors
    /// The application is not registered.
    pub fn restart_batch_focus(
        &mut self,
        batch: &mut BatchFocus,
        bus: &str,
        file_path: &str,
    ) -> Result<(), ErrorService> {
        self.check_object(bus, file_path)?;
        self.cancel_batch_focus(batch);
        let startup_state = Instant::now();
        let deadline = self.timeout_of_next_batch(bus);
        self.mirror.invalidate_token_transient(bus, file_path);
        batch.restart_service(bus, file_path, startup_state, deadline);
        if let Some(latency) = self
            .latencies
            .iter_mut()
            .find(|l| l.bus == bus && l.current_status(startup_state) == StateHealth::Omitted)
        {
            // The application does not answer: what there is gets presented.
            latency.skipped_cases += 1;
            (batch.completed_record, batch.outcome.deadline_elapsed) = (true, true);
        }
        let _ = self.advance_batch_focus(batch);
        Ok(())
    }

    /// Ask at once about an object of a busy application, which answers when it can.
    ///
    /// # Errors
    /// The application is not registered, or the first request could not be sent.
    pub fn send_patient_focus(
        &mut self,
        batch: &mut BatchFocus,
        bus: &str,
        file_path: &str,
    ) -> Result<StateBatchFocus, ErrorService> {
        self.check_object(bus, file_path)?;
        self.cancel_batch_focus(batch);
        batch.restart_service(bus, file_path, Instant::now(), PATIENT_TIMEOUT);
        self.advance_batch_focus(batch)
    }

    // Only a whole path of a known application can be asked.
    fn check_object(&self, bus: &str, file_path: &str) -> Result<(), ErrorMirror> {
        if self.mirror.application_layer(bus).is_none() {
            return Err(ErrorMirror::ApplicationUnknown);
        }
        if file_path.len() > CAPACITY_REFERENCE {
            return Err(ErrorMirror::PathTooLong);
        }
        Ok(())
    }

    /// Advances the focus batch without blocking: sends what fits, collects what arrived, and opens
    /// the next round when the previous one has finished. Applies the replies to the mirror.
    ///
    /// # Errors
    /// The connection loop was closed or a request could not be built.
    pub fn advance_batch_focus(
        &mut self,
        batch: &mut BatchFocus,
    ) -> Result<StateBatchFocus, ErrorService> {
        loop {
            if batch.completed_record {
                return Ok(StateBatchFocus::Completed(batch.outcome));
            }
            if !batch.in_progress
                && let Some(completed_record) = self.open_if_missing(batch)?
            {
                return Ok(completed_record);
            }
            if let RoundAdvanced::Continues = self.advance_round(batch)? {
                return Ok(StateBatchFocus::InProgress);
            }
            if let Some(completed_record) = self.close_round(batch) {
                return Ok(completed_record);
            }
        }
    }

    /// Opens the next round if none is in progress. Returns the result if the batch finished.
    fn open_if_missing(
        &mut self,
        batch: &mut BatchFocus,
    ) -> Result<Option<StateBatchFocus>, ErrorService> {
        let remaining = batch.upper_bound.saturating_duration_since(Instant::now());
        let toolkit = self
            .label_of(batch.bus.as_str())
            .and_then(|label| label.toolkit());
        // Chromium editor containers can extend beyond the usual discovery depth.
        let maximum_rounds = if toolkit == Some("Chromium") {
            HEIGHT_MAXIMUM
        } else {
            ROUNDS_MAXIMUM
        };
        if remaining.is_zero() || batch.processing_round >= maximum_rounds {
            batch.outcome.deadline_elapsed = remaining.is_zero();
            batch.outcome.too_deep = !remaining.is_zero();
            return Ok(Some(self.finish_batch_focus(batch)));
        }
        // The record mode comes from the toolkit of the batch's application (decision 0067): Qt and
        // unknown-toolkit ones are not sent `GetAll`.
        let operation_mode = ModeToken::de_toolkit(toolkit);
        let (quantity, rises) = plan_round(
            &self.mirror,
            &mut batch.current_bus,
            &mut batch.current_path,
            PlanOfRound {
                with_focus: batch.processing_round == 0,
                operation_mode,
            },
            &mut batch.tasks,
        );
        batch.amount_tasks = quantity;
        batch.rises = rises;
        if quantity == 0 {
            batch.outcome.complete_item = true;
            return Ok(Some(self.finish_batch_focus(batch)));
        }
        batch.processing_round += 1;
        self.open_round(batch, remaining)?;
        batch.in_progress = true;
        Ok(None)
    }

    /// Opens a round: chooses the direct connection if there is one, builds the targets and the
    /// requests in the batch storage, and sends them without waiting for replies.
    fn open_round(
        &mut self,
        batch: &mut BatchFocus,
        deadline: Duration,
    ) -> Result<(), ErrorService> {
        let straight = self.id_direct(batch.bus.as_str());
        let session = session_for(&mut self.bus, &mut self.direct_routes, straight)
            .ok_or(ErrorSession::WithoutResponse(EndRequest::ClosedState))?;
        batch.question = self.mirror.new_question();
        for task in &batch.tasks[..batch.amount_tasks] {
            self.mirror
                .expect_answers(batch.question, task.bus(), task.file_path());
        }
        let mut quantity = 0;
        for (item_index, task) in batch.tasks.iter().take(batch.amount_tasks).enumerate() {
            for search_query in task.queries() {
                let Some(gap) = batch.destinations.get_mut(quantity) else {
                    break;
                };
                *gap = (item_index, *search_query);
                quantity += 1;
            }
        }
        batch.amount_destinations = quantity;
        let requests = RequestsRound::assemble(
            &batch.tasks[..batch.amount_tasks],
            &batch.destinations[..quantity],
        );
        let amount_requests = requests.slice_view().len();
        session.open_batch(&mut batch.batch, requests.slice_view(), deadline)?;
        batch.straight = straight;
        batch.requests = amount_requests;
        batch.replies_received = 0;
        batch.expired_items = 0;
        batch.failed_items = 0;
        Ok(())
    }

    /// Sends what is missing of the current round and collects what arrived, applying it to the
    /// mirror. Returns whether the round finished.
    fn advance_round(&mut self, batch: &mut BatchFocus) -> Result<RoundAdvanced, ErrorService> {
        if !batch.in_progress {
            return Ok(RoundAdvanced::ClosedState);
        }
        let remaining = batch.upper_bound.saturating_duration_since(Instant::now());
        let Some(session) = session_for(&mut self.bus, &mut self.direct_routes, batch.straight)
        else {
            batch.expired_items = batch.expired_items.saturating_add(batch.requests);
            return Ok(RoundAdvanced::ClosedState);
        };
        let requests = RequestsRound::assemble(
            &batch.tasks[..batch.amount_tasks],
            &batch.destinations[..batch.amount_destinations],
        );
        if !remaining.is_zero() {
            session.continue_batch(&mut batch.batch, requests.slice_view(), remaining)?;
        }
        let mut destination = DestinationRound {
            tasks: &batch.tasks[..batch.amount_tasks],
            destinations: &batch.destinations[..batch.amount_destinations],
            question: batch.question,
            mirror: &mut self.mirror,
            draft: &mut self.draft,
        };
        let advance = session.collect_batch(
            &mut batch.batch,
            |item_position, end_point, correspondence| {
                destination.apply(item_position, end_point, correspondence);
            },
        )?;
        batch.replies_received = batch
            .replies_received
            .saturating_add(advance.replies_received);
        batch.expired_items = batch.expired_items.saturating_add(advance.expired_items);
        batch.failed_items = batch.failed_items.saturating_add(advance.failed_items);
        let finished_operation = batch.batch.completed_record(batch.requests)
            || (remaining.is_zero() && batch.batch.in_flight() == 0);
        if !finished_operation {
            return Ok(RoundAdvanced::Continues);
        }
        if remaining.is_zero() && !batch.batch.completed_record(batch.requests) {
            batch.expired_items = batch
                .expired_items
                .saturating_add(batch.requests.saturating_sub(batch.batch.delivered_items()))
                .saturating_add(batch.batch.in_flight());
            session.cancel_batch(&mut batch.batch);
        }
        Ok(RoundAdvanced::ClosedState)
    }

    /// Closes a round: adds up what it did and decides whether the batch continues with another or
    /// finishes. Returns the result if it finished.
    fn close_round(&mut self, batch: &mut BatchFocus) -> Option<StateBatchFocus> {
        batch.in_progress = false;
        batch.outcome.round_trips += 1;
        batch.outcome.requests += batch.batch.delivered_items();
        batch.outcome.replies_received += batch.replies_received;
        batch.outcome.expired_items += batch.expired_items;
        batch.outcome.faults += batch.failed_items;
        batch.outcome.objects += batch.amount_tasks;
        if batch.expired_items > 0 {
            batch.outcome.deadline_elapsed = true;
            return Some(self.finish_batch_focus(batch));
        }
        if repeats_role(&self.mirror, batch) {
            return None;
        }
        if ends_here(&self.mirror, batch) {
            batch.outcome.complete_item = true;
            return Some(self.finish_batch_focus(batch));
        }
        // Without a reply or progress nothing is tried again.
        if batch.replies_received == 0
            || !known(
                &self.mirror,
                batch.current_bus.as_str(),
                batch.current_path.as_str(),
            )
        {
            return Some(self.finish_batch_focus(batch));
        }
        None
    }

    /// Asks to cancel the batch's requests still in flight. Their results are discarded.
    pub fn cancel_batch_focus(&mut self, batch: &mut BatchFocus) {
        if !batch.in_progress {
            return;
        }
        let Some(session) = session_for(&mut self.bus, &mut self.direct_routes, batch.straight)
        else {
            return;
        };
        session.cancel_batch(&mut batch.batch);
    }

    /// Waits until the batch's margin for some result to arrive. It may return earlier.
    ///
    /// # Errors
    /// System error while waiting.
    fn wait_batch_focus(&self, batch: &BatchFocus) -> Result<bool, ErrorSession> {
        let session = match (batch.in_progress, batch.straight) {
            (true, Some(id)) => {
                match self
                    .direct_routes
                    .iter()
                    .find(|connection| connection.id == id)
                {
                    Some(connection) => &connection.session,
                    None => return Ok(false),
                }
            }
            _ => &self.bus,
        };
        let margin = batch
            .upper_bound
            .checked_add(Duration::from_secs(1))
            .unwrap_or(batch.upper_bound);
        session.wait_results(margin)
    }

    /// Closes the batch: measures how long it took and returns it as finished.
    fn finish_batch_focus(&mut self, batch: &mut BatchFocus) -> StateBatchFocus {
        batch.completed_record = true;
        self.close_batch(
            batch.bus.as_str(),
            batch.startup_state,
            batch.deadline,
            &mut batch.outcome,
        );
        StateBatchFocus::Completed(batch.outcome)
    }
}
