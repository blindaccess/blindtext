//! Loose requests that keep the replies of the other contexts.

use std::time::{Duration, Instant};

use infrastructure_dbus::{ClientLoop, EndRequest, ErrorLoop, IdentifierRequest, MessageText};

use super::{
    CONTEXT_LOOSE, ErrorSession, RequestBatch, SessionBus, result_of_request, write_request_batch,
};

/// Identity of a loose call within its session.
pub(crate) struct RequestLoose {
    context: u64,
    identifier: IdentifierRequest,
}

impl SessionBus {
    /// changes the deadline of the requests that follow.
    pub fn set_timeout(&mut self, deadline: Duration) {
        self.deadline = deadline;
    }

    /// makes the requests that follow end before this moment, or leaves them only with their deadline.
    pub(crate) const fn set_limit(&mut self, limit: Option<Instant>) {
        self.limit = limit;
    }

    /// how long the next request can take.
    pub(crate) fn timeout(&self) -> Duration {
        self.limit.map_or(self.deadline, |limit| {
            let remaining = limit.saturating_duration_since(Instant::now());
            self.deadline.min(remaining)
        })
    }

    pub(crate) fn start_loose(
        &mut self,
        request: &RequestBatch<'_>,
        deadline: Duration,
    ) -> Result<RequestLoose, ErrorSession> {
        self.send_loose(deadline, |client, context, deadline| {
            client.send_request(context, Some(deadline), |buffer_data, serial| {
                write_request_batch(buffer_data, serial, request)
            })
        })
    }

    pub(crate) fn collect_loose<R>(
        &mut self,
        request: &RequestLoose,
        read_from: impl FnOnce(&MessageText<'_>) -> Result<R, ErrorSession>,
    ) -> Option<Result<R, ErrorSession>> {
        self.take_loose(request, &mut Some(read_from))
    }

    pub(crate) fn abandon_loose(&mut self, request: &RequestLoose) {
        self.client.abandon(request.identifier);
    }

    /// Sends a request and waits for its result without collecting those of the other contexts.
    pub(super) fn wait_until_ready<R>(
        &mut self,
        transmit_message: impl FnOnce(
            &mut ClientLoop,
            u64,
            Duration,
        ) -> Result<IdentifierRequest, ErrorLoop>,
        read_from: impl FnOnce(&MessageText<'_>) -> Result<R, ErrorSession>,
    ) -> Result<R, ErrorSession> {
        let timeout = self.timeout();
        // The loop expires the request at its deadline. The margin covers the return notice.
        let upper_bound = Instant::now()
            .checked_add(timeout)
            .and_then(|instant| instant.checked_add(Duration::from_secs(1)))
            .ok_or(ErrorLoop::TimeoutInvalid)?;
        let request = self.send_loose(timeout, transmit_message)?;
        let outcome = self.receive_loose(&request, upper_bound, read_from);
        if outcome.is_err() {
            self.abandon_loose(&request);
        }
        outcome
    }

    fn send_loose(
        &mut self,
        deadline: Duration,
        transmit_message: impl FnOnce(
            &mut ClientLoop,
            u64,
            Duration,
        ) -> Result<IdentifierRequest, ErrorLoop>,
    ) -> Result<RequestLoose, ErrorSession> {
        // The high bit distinguishes loose requests from those belonging to a batch.
        self.context = self.context.wrapping_add(1) | CONTEXT_LOOSE;
        let identifier = transmit_message(&mut self.client, self.context, deadline)?;
        Ok(RequestLoose {
            context: self.context,
            identifier,
        })
    }

    fn receive_loose<R>(
        &mut self,
        request: &RequestLoose,
        upper_bound: Instant,
        read_from: impl FnOnce(&MessageText<'_>) -> Result<R, ErrorSession>,
    ) -> Result<R, ErrorSession> {
        let mut read_from = Some(read_from);
        loop {
            if let Some(outcome) = self.take_loose(request, &mut read_from) {
                return outcome;
            }
            if !self.client.wait_results(upper_bound)? {
                return Err(ErrorSession::WithoutResponse(EndRequest::Deadline));
            }
        }
    }

    fn take_loose<R>(
        &mut self,
        request: &RequestLoose,
        read_from: &mut Option<impl FnOnce(&MessageText<'_>) -> Result<R, ErrorSession>>,
    ) -> Option<Result<R, ErrorSession>> {
        let mut outcome = None;
        let pickup = self.client.collect_if(
            |other_item| other_item == request.context,
            |completed_record| {
                if let Some(read_from) = read_from.take() {
                    outcome = Some(result_of_request(
                        completed_record.end_point(),
                        completed_record.correspondence(),
                        read_from,
                    ));
                }
            },
        );
        outcome.or_else(|| {
            pickup
                .closed_item
                .then_some(Err(ErrorSession::WithoutResponse(EndRequest::ClosedState)))
        })
    }
}
