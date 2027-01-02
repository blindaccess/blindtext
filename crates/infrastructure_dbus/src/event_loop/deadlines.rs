//! When each request ends if nobody answers it, also while it waits for space to go out.

use std::time::Instant;

use super::{ErrorLoop, Load, LoopDbus};
use crate::loop_channels::RequestSent;
use crate::request_table::EndRequest;

impl LoopDbus {
    // End every request whose time has passed.
    pub(super) fn expire_deadlines(&mut self) {
        self.expire_at(Instant::now());
    }

    // The same, at a moment of the clock.
    pub(super) fn expire_at(&mut self, currently: Instant) {
        let Some(upper_bound) = self.closest_deadline() else {
            return;
        };
        if upper_bound > currently {
            return;
        }
        let is_late = |request: &RequestSent| request.expiry.is_some_and(|it| it <= currently);
        while let Some(place) = self.waiting.iter().position(is_late) {
            if let Some(request) = self.waiting.remove(place) {
                self.give_back_late(request);
            }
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

    // Send the calls that wait while they fit, in their order.
    pub(super) fn admit_waiting(&mut self) {
        while let Some(request) = self.waiting.pop_front() {
            if let Some(request) = self.admit_in_time(request) {
                self.waiting.push_front(request);
                return;
            }
        }
    }

    // Take a call that waits for space out of the queue.
    pub(super) fn retire_waiting(&mut self, serial: u32) -> Option<RequestSent> {
        let is_it = |request: &RequestSent| request.serial == serial;
        let place = self.waiting.iter().position(is_it)?;
        self.waiting.remove(place)
    }

    // Take the request of an answer, and tell whether its time had already passed. The clock may
    // come in the same turn as the answer, or after it.
    pub(super) fn take_answered(&mut self, serial: u32) -> Option<(Load, bool)> {
        let is_late = self.table.has_expired(serial, Instant::now());
        Some((self.table.finish_work(serial)?, is_late))
    }

    // Send a request, unless its time passed while others waited for space.
    fn admit_in_time(&mut self, request: RequestSent) -> Option<RequestSent> {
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

    // When the first of the requests that do not fit yet has to end.
    fn waiting_deadline(&self) -> Option<Instant> {
        self.waiting
            .iter()
            .filter_map(|request| request.expiry)
            .min()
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
