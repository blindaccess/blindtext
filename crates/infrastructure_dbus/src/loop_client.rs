//! End of the loop used by a client thread: it sends requests, cancels them and collects their
//! results.
//!
//! Everything goes through two single-producer, single-consumer rings, with preallocated messages:
//! the orders go to the loop and the results come back. Nothing blocks or allocates memory. Each
//! request works with its own buffer, reserved when the loop is created: the client writes the call
//! into it, the loop sends it and stores the reply in the same buffer, and the buffer returns to
//! the client inside the result. Each request ends exactly once and returns its buffer, also when
//! it is cancelled or the connection is closed.

mod pickup;

mod request_checks;

use request_checks::{expiry_of, written_length};

use std::collections::VecDeque;
use std::os::fd::{AsFd, BorrowedFd};
use std::sync::Arc;
use std::sync::atomic::{Ordering, fence};
use std::thread::Thread;
use std::time::{Duration, Instant};

use concurrency::{Consumer, ErrorSending, Producer};
use ffi_linux::{Errno, InterestSocket, wait_socket};

use crate::event_loop::{ConfigurationLoop, ErrorLoop};
use crate::faults::ErrorCable;
use crate::loop_channels::{AnswerCount, Order, RequestSent, ResultLoop, Shared};
use crate::masthead::MessageText;
use crate::request_table::{EmitterSerials, EndRequest, IdentifierRequest};

pub use pickup::Pickup;

struct SlotClient {
    /// The request's buffer; missing while the request is in flight.
    buffer_data: Option<Box<[u8]>>,
    /// Cancellation of the request occupying the slot has already been requested.
    cancelling: bool,
    abandoned: bool,
    /// The cancellation of an abandoned request that did not fit in the order ring.
    owed_cancel: Option<IdentifierRequest>,
}

/// End of the loop for a single client thread. It is not shared: its operations take `&mut self`.
pub struct ClientLoop {
    orders: Producer<Order>,
    results: Consumer<ResultLoop>,
    deferred: VecDeque<ResultLoop>,
    shared_value: Arc<Shared>,
    emitter: EmitterSerials,
    slots: Box<[SlotClient]>,
}

/// A finished request, seen from the function that collects it. The bytes are borrowed from the
/// request's buffer, which becomes free again once it has been processed.
#[derive(Clone, Copy, Debug)]
pub struct RequestFinished<'a> {
    serial: u32,
    order: u64,
    context: u64,
    end_point: EndRequest,
    bytes: &'a [u8],
}

impl<'a> RequestFinished<'a> {
    /// The identifier returned by `send_request`.
    #[must_use]
    pub const fn identifier(&self) -> IdentifierRequest {
        IdentifierRequest::from_serial(self.serial)
    }

    /// Its place among the answers of the loop, to compare with [`AnswerCount::now`].
    #[must_use]
    pub const fn order(&self) -> u64 {
        self.order
    }

    /// The context given when the request was sent.
    #[must_use]
    pub const fn context(&self) -> u64 {
        self.context
    }

    /// How it ended.
    #[must_use]
    pub const fn end_point(&self) -> EndRequest {
        self.end_point
    }

    /// Bytes of the reply or error message; empty if the request ended in another way.
    #[must_use]
    pub const fn bytes(&self) -> &'a [u8] {
        self.bytes
    }

    /// The reply or error message, for the reply decoders.
    ///
    /// # Errors
    /// The request did not end with a reply, or the message is not valid.
    pub fn correspondence(&self) -> Result<MessageText<'a>, ErrorCable> {
        MessageText::decode_message(self.bytes)
    }
}

impl From<&ClientLoop> for AnswerCount {
    /// The count of the answers, for whoever receives the signals of this loop.
    fn from(client: &ClientLoop) -> Self {
        Self(Arc::clone(&client.shared_value))
    }
}

impl ClientLoop {
    /// Wakes the loop after changing the deadline of an external watchdog.
    /// # Errors
    /// Error when notifying the loop's descriptor.
    pub fn wake_guard(&self) -> Result<(), ErrorLoop> {
        Ok(self.shared_value.alarm_loop.wake()?)
    }

    /// Registers the thread that is woken when there are new results, besides the descriptor. It
    /// serves the client's owner, who sleeps with `park_timeout` instead of waiting on the
    /// descriptor. It is registered only once: a second registration does not change the first.
    pub fn register_consumer(&self, threadlet: Thread) {
        let _ = self.shared_value.consumer.set(threadlet);
    }

    /// Creates the client with the buffers for all its requests. It is its only memory allocation.
    pub(crate) fn new(
        configuration: &ConfigurationLoop,
        orders: Producer<Order>,
        results: Consumer<ResultLoop>,
        shared_value: Arc<Shared>,
    ) -> Result<Self, ErrorLoop> {
        let slots = (0..configuration.requests)
            .map(|_| SlotClient {
                buffer_data: Some(vec![0_u8; configuration.bytes_message].into_boxed_slice()),
                cancelling: false,
                abandoned: false,
                owed_cancel: None,
            })
            .collect();
        Ok(Self {
            orders,
            results,
            deferred: VecDeque::with_capacity(configuration.requests),
            shared_value,
            emitter: EmitterSerials::new(configuration.requests)?,
            slots,
        })
    }

    /// Writes the call into the buffer of a new request and leaves it to the loop, without waiting
    /// for the reply. The result arrives later through [`gather`](Self::gather), with the given
    /// `context`. With `deadline`, if there is no reply in time, it ends with [`EndRequest::Deadline`].
    ///
    /// `author` receives the buffer and the serial the call must carry, and returns how many
    /// bytes it wrote from the start. The call must carry that serial: with another one, the reply
    /// is not matched and the request only ends by deadline.
    ///
    /// # Errors
    /// `RequestsInFlight` if all requests are in flight, `CommandsFull` if the order ring is full,
    /// `CallLarge` if the call does not fit in the request's buffer, `ClosedState` if the loop has
    /// ended or ends now because there are no more serials, or the error of `author`. In all cases the request is not recorded, and none of
    /// them blocks or allocates memory.
    pub fn send_request(
        &mut self,
        context: u64,
        deadline: Option<Duration>,
        author: impl FnOnce(&mut [u8], u32) -> Result<usize, ErrorCable>,
    ) -> Result<IdentifierRequest, ErrorLoop> {
        let expiry = expiry_of(deadline)?;
        if self.emitter.is_exhausted() {
            // its end is the notice that makes the owner open another connection
            self.shut()?;
            return Err(ErrorLoop::ClosedState);
        }
        let (item_index, identifier) = self.take_slot().ok_or(ErrorLoop::RequestsInFlight)?;
        let Some(mut buffer_data) = self
            .slots
            .get_mut(item_index)
            .and_then(|slot_index| slot_index.buffer_data.take())
        else {
            // No buffer: the loop ended with that request still on its way, and did not return it.
            self.emitter.release_input(item_index);
            return Err(ErrorLoop::ClosedState);
        };
        let length =
            match written_length(author(&mut buffer_data, identifier.serial()), &buffer_data) {
                Ok(length) => length,
                Err(error) => {
                    self.retrieve(item_index, buffer_data);
                    return Err(error);
                }
            };
        let request = RequestSent {
            serial: identifier.serial(),
            context,
            expiry,
            length,
            buffer_data,
        };
        self.order_sending(item_index, request)?;
        self.notify_loop();
        Ok(identifier)
    }

    /// Leaves the call in the ring; if it does not enter, the slot is free again.
    fn order_sending(&mut self, item_index: usize, request: RequestSent) -> Result<(), ErrorLoop> {
        let Err(error) = self.orders.transmit_message(Order::Dispatch(request)) else {
            return Ok(());
        };
        let closed_state = matches!(error, ErrorSending::ConsumerClosed(_));
        match error.in_element() {
            Order::Dispatch(request) => self.retrieve(item_index, request.buffer_data),
            Order::Cancel(_) | Order::Close => self.emitter.release_input(item_index),
        }
        Err(if closed_state {
            ErrorLoop::ClosedState
        } else {
            ErrorLoop::CommandsFull
        })
    }

    /// Asks to cancel a request: its later reply is ignored. The request ends anyway, once: with
    /// [`EndRequest::CancelledRequest`], or with its real result if it was already on its way. Returns
    /// `false` if the request had already ended, if the identifier is stale, or if cancellation was
    /// already requested.
    ///
    /// # Errors
    /// `CommandsFull` if the order ring is full, or `ClosedState` if the loop has ended.
    pub fn cancel(&mut self, identifier: IdentifierRequest) -> Result<bool, ErrorLoop> {
        let Some(item_index) = self.emitter.index_in_flight(identifier) else {
            return Ok(false);
        };
        let Some(slot_index) = self.slots.get_mut(item_index) else {
            return Ok(false);
        };
        if slot_index.cancelling {
            return Ok(false);
        }
        match self
            .orders
            .transmit_message(Order::Cancel(identifier.serial()))
        {
            Ok(()) => {
                slot_index.cancelling = true;
                self.notify_loop();
                Ok(true)
            }
            Err(ErrorSending::Filled(_)) => Err(ErrorLoop::CommandsFull),
            Err(ErrorSending::ConsumerClosed(_)) => Err(ErrorLoop::ClosedState),
        }
    }

    /// Asks the loop to finish, after serving the previous orders. Pending requests end with
    /// [`EndRequest::ClosedState`].
    ///
    /// # Errors
    /// `CommandsFull` if the order ring is full (to stop regardless, use
    /// [`ThreadLoop::halt`](crate::ThreadLoop::halt)), or `ClosedState` if the loop has already
    /// ended.
    pub fn shut(&mut self) -> Result<(), ErrorLoop> {
        match self.orders.transmit_message(Order::Close) {
            Ok(()) => {
                self.notify_loop();
                Ok(())
            }
            Err(ErrorSending::Filled(_)) => Err(ErrorLoop::CommandsFull),
            Err(ErrorSending::ConsumerClosed(_)) => Err(ErrorLoop::ClosedState),
        }
    }

    /// Sent requests whose result has not yet been collected.
    #[must_use]
    pub fn requests_in_flight(&self) -> usize {
        self.emitter.in_flight()
    }

    /// Descriptor that becomes readable when the loop leaves results, to wait on it with the
    /// thread's own `epoll`. After waking, [`consume_notice`](Self::consume_notice) must be called
    /// and all results collected.
    #[must_use]
    pub fn descriptor_results(&self) -> BorrowedFd<'_> {
        self.shared_value.alarm_client.as_fd()
    }

    /// Consumes the results notice. Returns `false` if there was none.
    ///
    /// # Errors
    /// System error.
    pub fn consume_notice(&self) -> Result<bool, ErrorLoop> {
        Ok(self.shared_value.alarm_client.consume()?)
    }

    /// Waits until `upper_bound` for a notice of new results, and consumes it. Returns `false` if the
    /// deadline expired. The notice is consumed before collecting, so no result is lost: the
    /// pattern is to wait, collect everything with [`gather`](Self::gather), and wait again.
    ///
    /// # Errors
    /// System error.
    pub fn wait_results(&self, upper_bound: Instant) -> Result<bool, ErrorLoop> {
        match wait_socket(
            self.shared_value.alarm_client.as_fd(),
            InterestSocket::Reading,
            upper_bound,
        ) {
            Ok(()) => self.consume_notice(),
            Err(Errno::TIMEDOUT) => Ok(false),
            Err(error) => Err(error.into()),
        }
    }

    /// Takes a free slot, or the one of an abandoned request that has already ended. Nobody else
    /// collects those: with all the slots in them, no request could ever be sent again.
    fn take_slot(&mut self) -> Option<(usize, IdentifierRequest)> {
        self.cancel_owed();
        self.emitter.record().or_else(|| {
            self.release_abandoned();
            self.emitter.record()
        })
    }

    /// Asks again for the cancellations that did not fit. Without them, a request that nobody answers
    /// would keep its slot for ever.
    fn cancel_owed(&mut self) {
        while let Some(place) = self
            .slots
            .iter()
            .position(|slot| slot.owed_cancel.is_some())
        {
            let owed = self
                .slots
                .get_mut(place)
                .and_then(|slot| slot.owed_cancel.take());
            if let Some(identifier) = owed
                && matches!(self.cancel(identifier), Err(ErrorLoop::CommandsFull))
            {
                if let Some(slot) = self.slots.get_mut(place) {
                    slot.owed_cancel = owed;
                }
                return;
            }
        }
    }

    /// Frees the slots of the abandoned requests that have already ended. The results that somebody
    /// waits for stay.
    fn release_abandoned(&mut self) {
        self.collect_if(|_| false, |_| {});
    }

    /// The request ended and its result has been processed: the buffer and the slot are free, and
    /// the old serial stops being valid.
    fn release_resource(&mut self, serial: u32, buffer_data: Box<[u8]>) {
        let identifier = IdentifierRequest::from_serial(serial);
        if let Some(item_index) = self.emitter.index_in_flight(identifier) {
            if let Some(slot_index) = self.slots.get_mut(item_index) {
                slot_index.buffer_data = Some(buffer_data);
                slot_index.cancelling = false;
                slot_index.abandoned = false;
                slot_index.owed_cancel = None;
            }
            self.emitter.return_output(item_index);
        }
    }

    /// Returns the buffer of a request that was not sent, and frees its slot.
    fn retrieve(&mut self, item_index: usize, buffer_data: Box<[u8]>) {
        if let Some(slot_index) = self.slots.get_mut(item_index) {
            slot_index.buffer_data = Some(buffer_data);
        }
        self.emitter.release_input(item_index);
    }

    /// Wakes the loop only if it is sleeping. The fence orders the publication of the order before
    /// reading `sleeping`, and the loop does the reverse: either it sees the order before sleeping,
    /// or it sees this notice.
    fn notify_loop(&self) {
        fence(Ordering::SeqCst);
        if self.shared_value.sleeping.load(Ordering::SeqCst) {
            // An owned eventfd does not fail; if it did, the loop would still check the ring on
            // waking.
            let _ = self.shared_value.alarm_loop.wake();
        }
    }
}

impl Drop for ClientLoop {
    fn drop(&mut self) {
        // Without a client nobody collects results: the loop stops.
        self.shared_value.halt.store(true, Ordering::SeqCst);
        let _ = self.shared_value.alarm_loop.wake();
    }
}
