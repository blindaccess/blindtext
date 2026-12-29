//! The state of the focus batch and its round, with the fixed storage reused (f11.031).
//!
//! The batch stores the bus and the current object in fixed-size buffers, the tasks and their
//! queries in arrays of the plan's ceiling, the round's targets and the state of the requests in
//! place. Building a batch reserves once; `restart_batch_focus` leaves it ready for another focus
//! without reserving again.

use std::time::{Duration, Instant};

use domain::TextFixed;

use crate::batch::Query;
use crate::mirror::Question;
use crate::session::BatchInFlight;

use super::super::{OBJECTS_PER_ROUND, ResultBatch, connections::DirectConnectionId};
use super::requests::Task;
use super::scheduling::Rise;
use super::{CAPACITY_REFERENCE, REQUESTS_PER_ROUND};

/// How a focus batch that does not block is going.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateBatchFocus {
    /// There are still requests in flight or rounds to open.
    InProgress,
    /// The batch finished: what the mirror has is what there is.
    Completed(ResultBatch),
}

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
        file_path: &str,
        startup_state: Instant,
        deadline: Duration,
    ) {
        self.bus.clear();
        // The fixed buffers never return an error.
        let _ = std::fmt::Write::write_str(&mut self.bus, bus);
        self.continue_from(bus, file_path);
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
    pub(super) fn continue_from(&mut self, bus: &str, file_path: &str) {
        self.current_bus.clear();
        self.current_path.clear();
        // The fixed buffers never return an error.
        let _ = std::fmt::Write::write_str(&mut self.current_bus, bus);
        let _ = std::fmt::Write::write_str(&mut self.current_path, file_path);
    }
}
