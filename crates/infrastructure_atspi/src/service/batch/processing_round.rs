//! The state of the focus batch and its round, with the fixed storage reused (f11.031).
//!
//! The batch stores the bus and the current object in fixed-size buffers, the tasks and their
//! queries in arrays of the plan's ceiling, the round's targets and the state of the requests in
//! place. Building a batch reserves once; `restart_batch_focus` leaves it ready for another focus
//! without reserving again.

use std::time::{Duration, Instant};

use accessible_mirror::{Mirror, Question};
use domain::TextFixed;
use infrastructure_dbus::{EndRequest, ErrorCable, MessageText};

use crate::batch::{Query, apply_response};
use crate::session::BatchInFlight;

use super::super::{OBJECTS_PER_ROUND, connections::DirectConnectionId};
use super::requests::Task;
use super::scheduling::Rise;
use super::{CAPACITY_REFERENCE, REQUESTS_PER_ROUND};
use application_layer::queries::ResultBatch;

/// Whether the current round has finished.
pub(super) enum RoundAdvanced {
    Continues,
    ClosedState,
}

/// The state of a focus batch that advances without blocking the thread that requested it.
pub struct BatchFocus {
    /// Bus of the application the data is requested from.
    pub(super) bus: TextFixed<CAPACITY_REFERENCE>,
    pub(super) startup_state: Instant,
    pub(super) deadline: Duration,
    pub(super) upper_bound: Instant,
    pub(super) processing_round: usize,
    /// Object from which the walk up through the parents continues.
    pub(super) current_bus: TextFixed<CAPACITY_REFERENCE>,
    pub(super) current_path: TextFixed<CAPACITY_REFERENCE>,
    pub(super) outcome: ResultBatch,
    /// There is a round in progress.
    pub(super) in_progress: bool,
    /// Identity of the direct connection used by the current round, if any.
    pub(super) straight: Option<DirectConnectionId>,
    /// The number of the questions of this round, which the events that come later change.
    pub(super) question: Question,
    /// Objects of the current round, with their queries.
    pub(super) tasks: [Task; OBJECTS_PER_ROUND],
    pub(super) amount_tasks: usize,
    /// Targets `(task, query)` of the round, in request order.
    pub(super) destinations: [(usize, Query); REQUESTS_PER_ROUND],
    pub(super) amount_destinations: usize,
    /// Requests of the current round.
    pub(super) batch: BatchInFlight,
    pub(super) requests: usize,
    pub(super) replies_received: usize,
    pub(super) expired_items: usize,
    pub(super) failed_items: usize,
    /// Something remains to go up: the next object is already in `current_bus`/`current_path`.
    pub(super) rises: Rise,
    /// Finished: `advance_batch_focus` returns the result.
    pub(super) completed_record: bool,
}

impl Default for BatchFocus {
    fn default() -> Self {
        Self::new()
    }
}

impl BatchFocus {
    /// Empty batch with all its storage; this is the only time it reserves.
    #[must_use]
    pub fn new() -> Self {
        Self {
            bus: TextFixed::new(),
            startup_state: Instant::now(),
            deadline: Duration::ZERO,
            upper_bound: Instant::now(),
            processing_round: 0,
            current_bus: TextFixed::new(),
            current_path: TextFixed::new(),
            outcome: ResultBatch::default(),
            in_progress: false,
            straight: None,
            question: Question::default(),
            tasks: [Task::new(); OBJECTS_PER_ROUND],
            amount_tasks: 0,
            destinations: [(0, Query::EntryRecord); REQUESTS_PER_ROUND],
            amount_destinations: 0,
            batch: BatchInFlight::new(),
            requests: 0,
            replies_received: 0,
            expired_items: 0,
            failed_items: 0,
            rises: Rise::No,
            completed_record: false,
        }
    }

    /// Leaves the batch ready for another object while keeping its storage: only clears and resets
    /// the counters, without reserving memory.
    pub(super) fn restart_service(
        &mut self,
        bus: &str,
        path: &str,
        startup_state: Instant,
        deadline: Duration,
    ) {
        self.bus.clear();
        // The fixed buffers never return an error.
        let _ = std::fmt::Write::write_str(&mut self.bus, bus);
        self.continue_from(bus, path);
        self.startup_state = startup_state;
        self.deadline = deadline;
        self.upper_bound = startup_state.checked_add(deadline).unwrap_or(startup_state);
        self.processing_round = 0;
        self.outcome = ResultBatch::default();
        self.in_progress = false;
        self.straight = None;
        self.amount_tasks = 0;
        self.amount_destinations = 0;
        self.requests = 0;
        self.replies_received = 0;
        self.expired_items = 0;
        self.failed_items = 0;
        self.rises = Rise::No;
        self.completed_record = false;
    }

    // Put the object from which the next round asks.
    pub(super) fn continue_from(&mut self, bus: &str, path: &str) {
        self.current_bus.clear();
        self.current_path.clear();
        // The fixed buffers never return an error.
        let _ = std::fmt::Write::write_str(&mut self.current_bus, bus);
        let _ = std::fmt::Write::write_str(&mut self.current_path, path);
    }
}

/// What is needed to apply a round's replies to the mirror.
pub(super) struct DestinationRound<'a, 'e> {
    pub(super) tasks: &'a [Task],
    pub(super) destinations: &'a [(usize, Query)],
    pub(super) question: Question,
    pub(super) mirror: &'e mut Mirror,
    pub(super) draft: &'e mut Vec<u8>,
    /// How many replies brought no data.
    pub(super) rejected: &'e mut usize,
}

impl DestinationRound<'_, '_> {
    /// Applies to the mirror the reply of a request in the round.
    pub(super) fn apply(
        &mut self,
        item_position: usize,
        end_point: EndRequest,
        correspondence: &Result<MessageText<'_>, ErrorCable>,
    ) {
        let is_useful = self.keep(item_position, end_point, correspondence);
        *self.rejected += usize::from(!is_useful);
    }

    // Keep the data of a reply, and tell whether it brought any.
    fn keep(
        &mut self,
        item_position: usize,
        end_point: EndRequest,
        correspondence: &Result<MessageText<'_>, ErrorCable>,
    ) -> bool {
        let (Some((item_index, search_query)), EndRequest::Response, Ok(correspondence)) = (
            self.destinations.get(item_position),
            end_point,
            correspondence,
        ) else {
            return false;
        };
        let Some(task) = self.tasks.get(*item_index) else {
            return false;
        };
        // A malformed reply leaves the data stale, and the batch continues.
        self.mirror
            .edit(task.bus(), task.path())
            .is_ok_and(|editor| {
                let mut editor = editor.of_question(self.question);
                apply_response(*search_query, correspondence, &mut editor, self.draft).is_ok()
            })
    }
}
