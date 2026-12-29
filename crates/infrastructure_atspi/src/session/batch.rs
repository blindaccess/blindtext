//! the batch of requests that is sent and collected in several calls, without waiting for replies.
//!
//! the session hands out one identifier per batch and stores it in the high bits of each request's
//! context; so each result is matched with its index without a separate table. the blocking one
//! (`call_batch`) uses these same pieces internally.

use std::time::{Duration, Instant};

use infrastructure_dbus::{EndRequest, ErrorCable, ErrorLoop, IdentifierRequest, MessageText};

use super::{
    BITS_INDEX_BATCH, ErrorSession, MAXIMUM_REQUESTS_BATCH, REQUESTS_SESSION, RequestBatch,
    SessionBus, write_request_batch,
};

/// what finished from a batch in one collection, without waiting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProgressBatch {
    /// requests with a reply, correct or with a d-bus error from the other end.
    pub replies_received: usize,
    /// requests that expired since the previous collection.
    pub expired_items: usize,
    /// requests that ended in another way since the previous collection.
    pub failed_items: usize,
}

/// a batch that is sent and collected in several calls, without waiting for replies when sending.
///
/// requests are sent in windows: what does not fit in flight is left for [`continue_batch`].
/// [`collect_batch`] gathers what finished and does not block.
///
/// [`continue_batch`]: SessionBus::continue_batch
/// [`collect_batch`]: SessionBus::collect_batch
pub struct BatchInFlight {
    /// identifies the contexts of this batch.
    id: u64,
    /// requests already sent.
    delivered_items: usize,
    /// sent requests whose reply has not been collected yet.
    in_flight: usize,
    /// identifiers of the requests in flight, to cancel them.
    identifiers: Vec<IdentifierRequest>,
    lock_sending: Option<ErrorLoop>,
}

impl BatchInFlight {
    /// empty batch, for the fixed storage of the focus batch (f11.031).
    pub(crate) fn new() -> Self {
        // no more than these are ever in flight, so a reused batch does not grow
        Self::with_room(REQUESTS_SESSION)
    }

    pub(crate) fn for_a_request() -> Self {
        Self::with_room(1)
    }

    // An empty batch with room to remember `requests` in flight.
    fn with_room(requests: usize) -> Self {
        Self {
            id: 0,
            delivered_items: 0,
            in_flight: 0,
            identifiers: Vec::with_capacity(requests),
            lock_sending: None,
        }
    }

    /// leaves the batch ready for another round, keeping what it already reserved: it does not
    /// reserve memory.
    pub(crate) fn restart_service(&mut self, id: u64) {
        self.id = id;
        self.delivered_items = 0;
        self.in_flight = 0;
        self.identifiers.clear();
        self.lock_sending = None;
    }

    /// requests already sent, with or without a reply.
    #[must_use]
    pub const fn delivered_items(&self) -> usize {
        self.delivered_items
    }

    /// sent requests whose reply has not been collected yet.
    #[must_use]
    pub const fn in_flight(&self) -> usize {
        self.in_flight
    }

    /// `true` if the `total` requests were already sent and none is in flight.
    #[must_use]
    pub fn completed_record(&self, total: usize) -> bool {
        self.delivered_items >= total && self.in_flight == 0
    }

    pub(super) fn take_lock(&mut self) -> Option<ErrorLoop> {
        self.lock_sending.take()
    }

    /// the context of one of the batch's requests.
    const fn context(&self, item_index: usize) -> u64 {
        (self.id << BITS_INDEX_BATCH) | (item_index as u64 & MAXIMUM_REQUESTS_BATCH as u64)
    }

    /// `true` if the context belongs to this batch; returns the index of the request.
    fn index_of(&self, context: u64) -> Option<usize> {
        if context >> BITS_INDEX_BATCH != self.id {
            return None;
        }
        usize::try_from(context & MAXIMUM_REQUESTS_BATCH as u64).ok()
    }
}

impl SessionBus {
    /// builds a batch and immediately sends the requests that fit in flight, without waiting for
    /// replies. those that do not fit are sent later with [`continue_batch`](Self::continue_batch),
    /// as [`collect_batch`](Self::collect_batch) frees room. does not block.
    ///
    /// # Errors
    /// the batch is too large for its context, or a send fails.
    pub(crate) fn start_batch(
        &mut self,
        requests: &[RequestBatch<'_>],
        deadline: Duration,
    ) -> Result<BatchInFlight, ErrorSession> {
        let mut batch = BatchInFlight::new();
        self.open_batch(&mut batch, requests, deadline)?;
        Ok(batch)
    }

    // Tell whether the connection has ended, so nothing else can be asked through it.
    pub(crate) fn is_closed(&self) -> bool {
        self.client.is_closed()
    }

    /// Whether half of the requests that fit at once are still free after another one. The ones that
    /// nobody waits for are counted only until they end.
    pub(crate) fn is_half_free(&mut self) -> bool {
        self.client.collect_if(|_| false, |_| {});
        2 * (self.client.requests_in_flight() + 1) <= super::REQUESTS_SESSION
    }

    /// leaves `batch` ready with a new identifier and sends the first batch. if the batch was
    /// already used, it keeps its storage: this is what allows serving consecutive focus events
    /// without reserving memory in steady state (f11.031).
    ///
    /// # Errors
    /// the batch is too large for its context, or a send fails.
    pub(crate) fn open_batch(
        &mut self,
        batch: &mut BatchInFlight,
        requests: &[RequestBatch<'_>],
        deadline: Duration,
    ) -> Result<(), ErrorSession> {
        if requests.len() > MAXIMUM_REQUESTS_BATCH {
            return Err(ErrorSession::BatchLarge);
        }
        self.batch_next = self.batch_next.wrapping_add(1) & ((1 << 51) - 1);
        batch.restart_service(self.batch_next);
        let outcome = self.continue_batch(batch, requests, deadline);
        if outcome.is_err() {
            self.cancel_batch(batch);
        }
        outcome
    }

    /// sends the batch's remaining requests while there is room in flight and time left. does not
    /// block: if there is no room, it returns and tries again next time.
    ///
    /// # Errors
    /// a request could not be built or the loop closed.
    pub(crate) fn continue_batch(
        &mut self,
        batch: &mut BatchInFlight,
        requests: &[RequestBatch<'_>],
        deadline: Duration,
    ) -> Result<(), ErrorSession> {
        batch.lock_sending = None;
        if deadline.is_zero() {
            return Ok(());
        }
        while let Some(request) = requests.get(batch.delivered_items) {
            let context = batch.context(batch.delivered_items);
            let delivered_message =
                self.client
                    .send_request(context, Some(deadline), |buffer_data, serial| {
                        write_request_batch(buffer_data, serial, request)
                    });
            match delivered_message {
                Ok(identifier) => {
                    batch.delivered_items += 1;
                    batch.in_flight += 1;
                    batch.identifiers.push(identifier);
                }
                Err(error @ (ErrorLoop::RequestsInFlight | ErrorLoop::CommandsFull)) => {
                    batch.lock_sending = Some(error);
                    break;
                }
                Err(other_item) => return Err(other_item.into()),
            }
        }
        Ok(())
    }

    /// Collects what finished from the batch without waiting. Keeps the results of other contexts.
    ///
    /// # Errors
    /// the loop closed and no results remain.
    pub(crate) fn collect_batch(
        &mut self,
        batch: &mut BatchInFlight,
        mut treat: impl FnMut(usize, EndRequest, &Result<MessageText<'_>, ErrorCable>),
    ) -> Result<ProgressBatch, ErrorSession> {
        let mut advance = ProgressBatch::default();
        let id = batch.id;
        let pickup = self.client.collect_if(
            |context| context >> BITS_INDEX_BATCH == id,
            |completed_record| {
                let Some(item_index) = batch.index_of(completed_record.context()) else {
                    return;
                };
                batch.in_flight = batch.in_flight.saturating_sub(1);
                let ended = completed_record.identifier();
                batch.identifiers.retain(|identifier| *identifier != ended);
                match completed_record.end_point() {
                    end_point @ (EndRequest::Response | EndRequest::ErrorRemote) => {
                        advance.replies_received += 1;
                        treat(item_index, end_point, &completed_record.correspondence());
                    }
                    EndRequest::Deadline => advance.expired_items += 1,
                    EndRequest::ClosedState
                    | EndRequest::CancelledRequest
                    | EndRequest::OverLimit
                    | EndRequest::Denied => advance.failed_items += 1,
                }
            },
        );
        if pickup.closed_item && batch.in_flight > 0 {
            return Err(ErrorSession::WithoutResponse(EndRequest::ClosedState));
        }
        Ok(advance)
    }

    /// asks to cancel the batch's requests still in flight. their results, if they arrive, are
    /// discarded on collection. does not block.
    pub(crate) fn cancel_batch(&mut self, batch: &mut BatchInFlight) {
        for identifier in batch.identifiers.drain(..) {
            self.client.abandon(identifier);
        }
    }

    /// waits up to `upper_bound` for the loop to leave new results and consumes the notice. the pattern
    /// is wait, collect and wait again; it collects nothing by itself.
    ///
    /// # Errors
    /// System error while waiting.
    pub(crate) fn wait_results(&self, upper_bound: Instant) -> Result<bool, ErrorSession> {
        Ok(self.client.wait_results(upper_bound)?)
    }
}

/// what to do after a collection of the blocking batch.
#[derive(Clone, Copy)]
pub(super) enum Step {
    /// nothing is left to send or to wait for.
    Completed,
    /// requests remain to be sent and there is room for some: the next turn sends them.
    Follow,
    /// there are requests in flight: wait for their results.
    Wait,
}

/// decides the next step of the blocking batch.
pub(super) fn next_step(
    batch: &BatchInFlight,
    total: usize,
    there_is_error: bool,
    remaining: Duration,
    advance: ProgressBatch,
) -> Step {
    let can_send = !there_is_error && !remaining.is_zero() && batch.delivered_items() < total;
    if batch.completed_record(total)
        || (batch.in_flight() == 0 && (there_is_error || remaining.is_zero()))
    {
        Step::Completed
    } else if batch.in_flight() == 0 || can_send && advance != ProgressBatch::default() {
        Step::Follow
    } else {
        Step::Wait
    }
}

/// how a batch ended.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BatchSummary {
    /// requests with a reply, correct or with a d-bus error from the other end.
    pub replies_received: usize,
    /// requests with no reply in time, including those that were never even sent.
    pub expired_items: usize,
    /// requests that ended otherwise: closed connection, reply that does not fit, rejection.
    pub failed_items: usize,
    /// batch requests that were sent without waiting for the previous reply.
    pub delivered_items: usize,
}

#[cfg(all(test, target_os = "linux"))]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::*;
    use crate::session::{ArgumentsBatch, OptionsSession};
    use crate::tests_common::private_bus::BusPrivate;

    // Run a batch of `total` requests to its end.
    fn run(session: &mut SessionBus, batch: &mut BatchInFlight, total: usize) {
        let request = RequestBatch {
            destination: Some("org.freedesktop.DBus"),
            file_path: b"/org/freedesktop/DBus",
            interface: "org.freedesktop.DBus",
            member: "GetId",
            call_arguments: ArgumentsBatch::NothingSelected,
        };
        let requests = vec![request; total];
        let deadline = Duration::from_secs(5);
        let limit = Instant::now() + deadline;
        session.open_batch(batch, &requests, deadline).unwrap();
        while !batch.completed_record(total) {
            assert!(Instant::now() < limit, "the batch does not end");
            session.wait_results(limit).unwrap();
            session.collect_batch(batch, |_, _, _| {}).unwrap();
            session.continue_batch(batch, &requests, deadline).unwrap();
        }
    }

    // A reused batch keeps the room it had, however many requests the next round sends.
    #[test]
    fn a_larger_round_does_not_grow_the_identifiers() {
        let bus = BusPrivate::new();
        let mut session = SessionBus::open_with(
            &bus.direction_value,
            Duration::from_secs(5),
            OptionsSession::bus(),
            |_| {},
        )
        .unwrap();
        let mut batch = BatchInFlight::new();
        run(&mut session, &mut batch, 1);
        let room = batch.identifiers.capacity();
        run(&mut session, &mut batch, 3 * REQUESTS_SESSION);
        assert_eq!(batch.identifiers.capacity(), room);
        assert_eq!(batch.identifiers.len(), 0);
    }
}
