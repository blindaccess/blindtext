//! When each request ends if nobody answers it, also while it waits for space to go out.

use std::time::Instant;

use super::{ErrorLoop, LoopDbus};
use crate::loop_channels::{Order, RequestSent};
use crate::request_table::EndRequest;

impl LoopDbus {
    // End every request whose time has passed.
    pub(super) fn expire_deadlines(&mut self) {
        let Some(upper_bound) = self.closest_deadline() else {
            return;
        };
        let currently = Instant::now();
        if upper_bound > currently {
            return;
        }
        if self
            .waiting_deadline()
            .is_some_and(|deadline| deadline <= currently)
            && let Some(Order::Dispatch(request)) = self.brought_forward.take()
        {
            self.blocked_item = false;
            self.give_back_late(request);
        }
        while let Some((serial, loading)) = self.table.extract_expired(currently) {
            self.retire_unsent(serial);
            self.deliver(
                serial,
                loading.context,
                EndRequest::Deadline,
                0,
                loading.buffer_data,
            );
        }
        self.next_timeout = self.table.upcoming_expiry();
    }

    // Send a request, unless its time passed while others waited for space.
    pub(super) fn admit_in_time(&mut self, request: RequestSent) -> Option<RequestSent> {
        if request
            .expiry
            .is_some_and(|expiry| expiry <= Instant::now())
        {
            self.give_back_late(request);
            return None;
        }
        self.admit(request)
    }

    // Return a request that was never sent to the client that waits for it.
    fn give_back_late(&mut self, request: RequestSent) {
        self.deliver(
            request.serial,
            request.context,
            EndRequest::Deadline,
            0,
            request.buffer_data,
        );
    }

    // When the request that does not fit yet has to end.
    const fn waiting_deadline(&self) -> Option<Instant> {
        match &self.brought_forward {
            Some(Order::Dispatch(request)) => request.expiry,
            _ => None,
        }
    }

    fn closest_deadline(&self) -> Option<Instant> {
        [self.next_timeout, self.waiting_deadline()]
            .into_iter()
            .flatten()
            .min()
    }

    // Set the only clock to the closest deadline if it changed.
    pub(super) fn assemble_clock(
        &self,
        armed: &mut Option<Instant>,
        guard: Option<Instant>,
    ) -> Result<(), ErrorLoop> {
        let deadline = [self.closest_deadline(), guard].into_iter().flatten().min();
        if deadline != *armed {
            let remaining =
                deadline.map(|upper_bound| upper_bound.saturating_duration_since(Instant::now()));
            self.clock.assemble(remaining)?;
            *armed = deadline;
        }
        Ok(())
    }
}
