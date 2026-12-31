//! What the client orders: calls to send, cancellations and the end.

use std::sync::atomic::{Ordering, fence};

use concurrency::Reading;

use super::{Load, LoopDbus};
use crate::loop_channels::{Order, RequestSent};
use crate::request_table::{EndRequest, Rejection};

/// Commands it serves per cycle. If more remain, the next cycle starts without sleeping.
const COMMANDS_PER_TURN: usize = 256;

impl LoopDbus {
    /// Serves the client's commands in the order they arrived. A call that does not fit in the
    /// output queue holds the ones after it, but no cancellation. Returns `true` if it must
    /// terminate.
    pub(super) fn handle_commands(&mut self) -> bool {
        let must_end = self.take_commands();
        self.admit_waiting();
        must_end
    }

    pub(super) fn take_commands(&mut self) -> bool {
        for _ in 0..COMMANDS_PER_TURN {
            let order = match self.brought_forward.take() {
                Some(order) => order,
                None => match self.orders.receive() {
                    Reading::Element(order) => order,
                    Reading::Blank => return false,
                    // The client left: nobody will read more results.
                    Reading::Disconnected => return true,
                },
            };
            match order {
                Order::Close => return true,
                Order::Cancel(serial) => self.cancel(serial),
                Order::Dispatch(request) => self.waiting.push_back(request),
            }
        }
        false
    }

    /// Copies the call into the output queue and records the request. Returns the request if the
    /// queue has no room yet.
    pub(super) fn admit(&mut self, request: RequestSent) -> Option<RequestSent> {
        if !self.queue_bytes(&request) {
            if self.ready_state > 0 && request.length <= request.buffer_data.len() {
                return Some(request);
            }
            // It would never fit: the client should never have sent it.
            self.deny(request.serial, request.context, request.buffer_data);
            return None;
        }
        let RequestSent {
            serial,
            context,
            expiry,
            length,
            buffer_data,
        } = request;
        let load = Load {
            context,
            buffer_data,
        };
        match self.table.register_entry(serial, load, expiry) {
            Ok(()) => {
                self.note_queued(serial, length);
                self.next_timeout = match (self.next_timeout, expiry) {
                    (Some(next), Some(new)) => Some(next.min(new)),
                    (next, new) => next.or(new),
                };
            }
            Err(Rejection { loading, .. }) => {
                self.deny(serial, loading.context, loading.buffer_data);
            }
        }
        None
    }

    /// Copies the bytes of a call after the ones that wait. Returns `false` if they do not fit.
    fn queue_bytes(&mut self, request: &RequestSent) -> bool {
        let destination = self
            .output_result
            .get_mut(self.ready_state..)
            .and_then(|free| free.get_mut(..request.length));
        let origin = request.buffer_data.get(..request.length);
        let (Some(destination), Some(origin)) = (destination, origin) else {
            return false;
        };
        destination.copy_from_slice(origin);
        true
    }

    /// Returns a request that did not get to leave.
    fn deny(&mut self, serial: u32, context: u64, buffer_data: Box<[u8]>) {
        self.deliver(serial, context, EndRequest::Denied, 0, buffer_data);
    }

    // Whether the first call that waits can go to the output now.
    fn fits_the_waiting(&self) -> bool {
        let free = self.output_result.len().saturating_sub(self.ready_state);
        self.waiting
            .front()
            .is_some_and(|request| self.ready_state == 0 || free >= request.length)
    }

    /// Before sleeping it announces that it is sleeping, and looks at the ring again: whoever
    /// leaves an order after that announcement wakes the loop through the `eventfd`, and whoever
    /// left it before finds it here. Returns `true` if there is an order to serve without sleeping.
    pub(super) fn there_is_commands_before_of_sleep(&mut self) -> bool {
        self.shared_value.sleeping.store(true, Ordering::SeqCst);
        fence(Ordering::SeqCst);
        let there_is = self.shared_value.halt.load(Ordering::SeqCst)
            || self.fits_the_waiting()
            || self.look_commands();
        if there_is {
            self.shared_value.sleeping.store(false, Ordering::SeqCst);
        }
        there_is
    }

    /// Advances the next order if the ring has one. `true` if there is something to serve.
    fn look_commands(&mut self) -> bool {
        if self.brought_forward.is_some() {
            return true;
        }
        match self.orders.receive() {
            Reading::Element(order) => {
                self.brought_forward = Some(order);
                true
            }
            // The client left: it is served in the next cycle.
            Reading::Disconnected => true,
            Reading::Blank => false,
        }
    }
}
