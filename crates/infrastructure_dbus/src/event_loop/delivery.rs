//! What goes to the client and to the signal function, and the end of all the requests.

use std::os::fd::OwnedFd;
use std::sync::atomic::Ordering;

use concurrency::Reading;
use ffi_linux::MAX_DESCRIPTORS_RECEIVED;

use super::{ErrorLoop, Load, LoopDbus};
use crate::connection_input::InputConnection;
use crate::loop_channels::{Order, ResultLoop};
use crate::masthead::MessageText;
use crate::request_table::{EndRequest, classify_response};

impl LoopDbus {
    /// Leaves the result of a request in the client's ring. The ring has room for all requests in
    /// flight, so it never fills; if the client left, the result is discarded.
    pub(super) fn deliver(
        &mut self,
        serial: u32,
        context: u64,
        end_point: EndRequest,
        length: usize,
        buffer_data: Box<[u8]>,
    ) {
        let answers = self.shared_value.answers.load(Ordering::Relaxed);
        let order = answers.saturating_add(1);
        let outcome = ResultLoop {
            serial,
            order,
            context,
            end_point,
            length,
            buffer_data,
        };
        if self.results.transmit_message(outcome).is_ok() {
            self.shared_value.answers.store(order, Ordering::Relaxed);
            self.results_new = true;
        }
    }

    pub(super) fn notify_results(&mut self) -> Result<(), ErrorLoop> {
        if self.results_new {
            self.results_new = false;
            self.shared_value.alarm_client.wake()?;
            if let Some(consumer) = self.shared_value.consumer.get() {
                consumer.unpark();
            }
        }
        Ok(())
    }

    /// Delivers every complete message received; each reply reaches the client before later signals.
    pub(super) fn drain_contents(
        &mut self,
        input_entry: &mut InputConnection<'_>,
        signals: &mut dyn FnMut(&MessageText<'_>),
    ) -> Result<(), ErrorLoop> {
        loop {
            // Any message may bring as many as one read can take. The loop closes them.
            let mut descriptors: [Option<OwnedFd>; MAX_DESCRIPTORS_RECEIVED] =
                std::array::from_fn(|_| None);
            match input_entry.with_first_message(&mut descriptors, |correspondence| {
                self.dispatch(correspondence, signals);
            }) {
                Ok(Some(())) => self.notify_results()?,
                Ok(None) => {
                    if self.skip_exceeded(input_entry)? {
                        continue;
                    }
                    return Ok(());
                }
                Err(error) if error.only_discard_a_message() => self.end_left_out(input_entry)?,
                Err(error) => return Err(error.into()),
            }
        }
    }

    pub(super) fn dispatch(
        &mut self,
        correspondence: &MessageText<'_>,
        signals: &mut dyn FnMut(&MessageText<'_>),
    ) {
        if let Some((serial, end_point)) = classify_response(correspondence) {
            if let Some((loading, is_late)) = self.take_answered(serial) {
                let Load {
                    context,
                    mut buffer_data,
                } = loading;
                let bytes = correspondence.bytes();
                match buffer_data.get_mut(..bytes.len()) {
                    _ if is_late => {
                        self.deliver(serial, context, EndRequest::Deadline, 0, buffer_data);
                    }
                    Some(destination) => {
                        destination.copy_from_slice(bytes);
                        self.deliver(serial, context, end_point, bytes.len(), buffer_data);
                    }
                    None => self.deliver(serial, context, EndRequest::OverLimit, 0, buffer_data),
                }
            }
        } else {
            self.dispatch_incoming(correspondence, signals);
        }
    }

    /// On finishing: every request the loop knows, in the table, in the order ring or advanced,
    /// ends with `ClosedState` and returns its buffer.
    pub(super) fn close_all(&mut self) {
        self.take_commands();
        while let Reading::Element(order) = self.orders.receive() {
            if let Order::Dispatch(request) = order {
                self.waiting.push_back(request);
            }
        }
        while let Some(request) = self.waiting.pop_front() {
            self.deliver(
                request.serial,
                request.context,
                EndRequest::ClosedState,
                0,
                request.buffer_data,
            );
        }
        while let Some((serial, loading)) = self.table.extract_any() {
            self.deliver(
                serial,
                loading.context,
                EndRequest::ClosedState,
                0,
                loading.buffer_data,
            );
        }
    }
}
