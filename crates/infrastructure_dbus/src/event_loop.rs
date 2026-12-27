//! Connection loop: a dedicated thread, `hilo_bus`, that waits with `epoll` on the socket, the
//! client's commands (`eventfd`) and the nearest deadline (`timerfd`).
//!
//! The loop thread is the only owner of the request table, the socket and the buffers. The client
//! ([`ClienteLazo`]) shares no state with it: it leaves commands (send, cancel, close) in a
//! single-producer, single-consumer ring, and the loop returns the results through another. Nobody
//! takes locks or allocates memory per request: the table, each request's buffers, the output queue
//! and the rings are created once, with fixed capacity.
//!
//! The loop sends what is pending (with `EPOLLOUT` if the socket does not accept everything), reads
//! with [`EntradaConexion`], matches the replies with the table, and delivers signals to a function
//! of the caller, on its own thread, without copying them and before decoding their body.

use std::collections::VecDeque;
use std::io;
use std::os::fd::OwnedFd;
use std::sync::Arc;
use std::sync::atomic::{Ordering, fence};
use std::sync::mpsc::SyncSender;
use std::thread::JoinHandle;
use std::time::Instant;

use concurrency::{Consumer, ErrorCreationRing, Producer, Reading, create_ring};
use ffi_linux::{ClockTimeout, Errno, MAX_DESCRIPTORS_RECEIVED, WaitEpoll};
use thiserror::Error;

use crate::connection::ConnectionUnix;
use crate::connection_input::{ErrorInput, InputConnection};
use crate::faults::ErrorCable;
use crate::loop_channels::{Order, RequestSent, ResultLoop, Shared};
use crate::loop_client::ClientLoop;
use crate::masthead::MessageText;
use crate::reception::Reception;
use crate::request_table::{
    EndRequest, ErrorRequests, TableRequests, classify_header, classify_response,
};

// Route opt-in method replies through the socket's output buffer.
mod deadlines;
mod incoming_methods;
mod launch;
mod outgoing;
mod socket_drain;

pub use incoming_methods::MethodResponder;

const TOKEN_SOCKET: u64 = 0;
const TOKEN_COMMANDS: u64 = 1;
const TOKEN_TIMEOUT: u64 = 2;
/// Commands it serves per cycle. If more remain, the next cycle starts without sleeping.
const COMMANDS_PER_TURN: usize = 256;

/// Errors of the loop and of its requests.
#[derive(Debug, Error)]
pub enum ErrorLoop {
    #[error(transparent)]
    Requests(#[from] ErrorRequests),
    #[error("todos los pedidos están en vuelo")]
    RequestsInFlight,
    #[error("el anillo de órdenes del lazo está lleno")]
    CommandsFull,
    #[error("la llamada no cabe en el búfer del pedido")]
    CallLarge,
    #[error("la conexión está cerrada o el lazo se detuvo")]
    ClosedState,
    #[error("el plazo no se puede representar")]
    TimeoutInvalid,
    #[error("la configuración del lazo no es válida")]
    ConfigurationInvalidates,
    #[error("no hay memoria para crear el lazo")]
    WithoutMemory,
    #[error("el hilo del lazo terminó con un pánico")]
    ThreadFallen,
    #[error(transparent)]
    Cable(ErrorCable),
    #[error(transparent)]
    Input(#[from] ErrorInput),
    #[error("falló una operación del sistema: {0}")]
    Platform(#[source] io::Error),
}

impl From<Errno> for ErrorLoop {
    fn from(error: Errno) -> Self {
        Self::Platform(io::Error::from_raw_os_error(error.raw_os_error()))
    }
}

impl From<ErrorCreationRing> for ErrorLoop {
    fn from(error: ErrorCreationRing) -> Self {
        match error {
            ErrorCreationRing::CapacityZero | ErrorCreationRing::CapacityExcessive => {
                Self::ConfigurationInvalidates
            }
            ErrorCreationRing::ReserveFailed => Self::WithoutMemory,
        }
    }
}

/// Fixed sizes of the loop. Everything is allocated on creation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConfigurationLoop {
    /// Requests in flight at once. Each has its own buffer.
    pub requests: usize,
    /// Commands that fit in the client-to-loop ring before sending fails.
    pub orders: usize,
    /// Bytes of each request's buffer: the limit for the call and for the reply.
    pub bytes_message: usize,
    /// Bytes of calls pending to send. It cannot be smaller than `bytes_mensaje`.
    pub bytes_output: usize,
    /// Bytes of the receive buffer: the limit for what accumulates from the socket.
    pub bytes_reception: usize,
}

impl Default for ConfigurationLoop {
    fn default() -> Self {
        Self {
            requests: 256,
            orders: 512,
            bytes_message: 16 * 1024,
            bytes_output: 64 * 1024,
            bytes_reception: 64 * 1024,
        }
    }
}

impl ConfigurationLoop {
    fn validate_value(&self) -> Result<(), ErrorLoop> {
        let validates = self.requests > 0
            && self.orders > 0
            && self.bytes_message > 0
            && self.bytes_output >= self.bytes_message
            && self.bytes_reception > 0;
        if validates {
            Ok(())
        } else {
            Err(ErrorLoop::ConfigurationInvalidates)
        }
    }
}

/// Why the loop ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReasonEnd {
    /// Someone stopped it: a close command, [`HiloLazo::detener`], or the client being dropped.
    Stopped,
    /// The other end closed the socket.
    ConnectionClosed,
}

/// What the loop keeps for each request in flight.
struct Load {
    context: u64,
    buffer_data: Box<[u8]>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Output {
    Open,
    ClosedState,
}

/// The loop, ready to run with [`ejecutar`](Self::ejecutar) on the current thread, or on its own
/// thread with [`lanzar`](Self::lanzar).
pub struct LoopDbus {
    connection: ConnectionUnix,
    /// Receive buffer; the loop lends it to the reception when it runs.
    storage: Box<[u8]>,
    /// Bytes left over from authentication, to deliver first.
    extra_data: Box<[u8]>,
    descriptors_negotiated: bool,
    clock: ClockTimeout,
    table: TableRequests<Load>,
    /// Lower bound of the nearest expiry: it may be earlier than the real one, never later. It
    /// avoids walking the table on every cycle.
    next_timeout: Option<Instant>,
    /// Calls written and still unsent: they occupy `salida[..listo]`.
    output_result: Box<[u8]>,
    ready_state: usize,
    outgoing: outgoing::Outgoing,
    orders: Consumer<Order>,
    results: Producer<ResultLoop>,
    shared_value: Arc<Shared>,
    /// An order already taken from the ring and not yet served.
    brought_forward: Option<Order>,
    /// The calls that do not fit in the output queue yet, in their order. There are never more than
    /// the requests in flight.
    waiting: VecDeque<RequestSent>,
    /// Results were delivered that the client does not know yet.
    results_new: bool,
    methods: Option<incoming_methods::IncomingMethods>,
}

impl LoopDbus {
    /// Creates everything the loop needs, with its fixed capacity, and the client that handles it.
    /// It is the only memory allocation of its lifetime.
    ///
    /// `conexion` must be authenticated. `entrada` is the reception from that authentication: it
    /// may carry leftover bytes, which the loop delivers first.
    ///
    /// # Errors
    /// Invalid configuration, insufficient memory, or a system error when creating the descriptors.
    pub fn new_item(
        configuration: ConfigurationLoop,
        connection: ConnectionUnix,
        input_entry: &InputConnection<'_>,
    ) -> Result<(Self, ClientLoop), ErrorLoop> {
        configuration.validate_value()?;
        let extra_data: Box<[u8]> = input_entry.bytes_pending().into();
        if extra_data.len() > configuration.bytes_reception {
            return Err(ErrorLoop::ConfigurationInvalidates);
        }
        // The orders of each request and the cancel orders fit, and the results never fill up:
        // there is at most one result per request in flight.
        let (producer_commands, consumer_commands) = create_ring(configuration.orders)?;
        let (producer_results, consumer_results) = create_ring(configuration.requests)?;
        let shared_value = Arc::new(Shared::new_item()?);
        let client = ClientLoop::new_item(
            &configuration,
            producer_commands,
            consumer_results,
            Arc::clone(&shared_value),
        )?;
        let event_loop = Self {
            connection,
            storage: vec![0_u8; configuration.bytes_reception].into_boxed_slice(),
            extra_data,
            descriptors_negotiated: input_entry.descriptors_negotiated(),
            clock: ClockTimeout::new_item()?,
            table: TableRequests::new_instance(configuration.requests)?,
            next_timeout: None,
            output_result: vec![0_u8; configuration.bytes_output].into_boxed_slice(),
            ready_state: 0,
            outgoing: outgoing::Outgoing::new(),
            orders: consumer_commands,
            results: producer_results,
            shared_value,
            brought_forward: None,
            waiting: VecDeque::with_capacity(configuration.requests),
            results_new: false,
            methods: None,
        };
        Ok((event_loop, client))
    }

    /// Creates the loop and runs it on its own thread, `hilo_bus`. Returns the thread, to stop and
    /// join it, and the client that handles it.
    ///
    /// `senales` receives each incoming signal borrowed from the receive buffer, without copying
    /// and with its body already validated, on the loop thread. **It must not block or wait**:
    /// while it runs, the loop does not send, does not read and does not complete requests. It must
    /// not panic either: the thread would end and the pending requests would be closed. If it needs
    /// long work, it must hand it to another thread through a ring. Incoming method calls, and the
    /// descriptors they carry, are discarded.
    ///
    /// # Errors
    /// The errors of [`nuevo`](Self::nuevo), failure to create the thread, or a system error
    /// preparing its `epoll`.
    pub fn fire<F>(
        configuration: ConfigurationLoop,
        connection: ConnectionUnix,
        input_entry: &InputConnection<'_>,
        signals: F,
    ) -> Result<(ThreadLoop, ClientLoop), ErrorLoop>
    where
        F: FnMut(&MessageText<'_>) + Send + 'static,
    {
        Self::launch_with_guard(configuration, connection, input_entry, signals, || {
            (None, false)
        })
    }

    /// Runs a watchdog on the loop thread. Returns its next monotonic deadline; it is invoked again
    /// when that deadline expires. The bool requests stopping and closing the connection. It must
    /// be bounded, without allocating or blocking. Whoever changes the deadline must wake the loop
    /// with `ClienteLazo::despertar_guardia`.
    /// # Errors
    /// The same errors as `lanzar`.
    pub fn launch_with_guard<F, G>(
        configuration: ConfigurationLoop,
        connection: ConnectionUnix,
        input_entry: &InputConnection<'_>,
        signals: F,
        guard: G,
    ) -> Result<(ThreadLoop, ClientLoop), ErrorLoop>
    where
        F: FnMut(&MessageText<'_>) + Send + 'static,
        G: FnMut() -> (Option<Instant>, bool) + Send + 'static,
    {
        let (event_loop, client) = Self::new_item(configuration, connection, input_entry)?;
        Ok((event_loop.start(signals, guard)?, client))
    }

    /// Runs the loop on the current thread until it stops or the connection is closed. The usual
    /// choice is [`lanzar`](Self::lanzar); this is for when the caller already has the thread, and
    /// for measuring. `senales` has the same rules as in `lanzar`: it must not block.
    ///
    /// On return, with success or error, all pending requests have already ended with
    /// `EndRequest::ClosedState`, and new ones fail with `ErrorLoop::ClosedState`. One that entered
    /// during the closing has no result: whoever waits for it learns so through `closed_item`.
    ///
    /// # Errors
    /// Protocol violations, read or write errors other than a close, and system errors in `epoll`.
    pub fn execute(
        self,
        signals: &mut dyn FnMut(&MessageText<'_>),
    ) -> Result<ReasonEnd, ErrorLoop> {
        self.execute_notifying(None, signals, &mut || (None, false))
    }

    fn execute_notifying(
        mut self,
        notice: Option<&SyncSender<Result<(), Errno>>>,
        signals: &mut dyn FnMut(&MessageText<'_>),
        guard: &mut dyn FnMut() -> (Option<Instant>, bool),
    ) -> Result<ReasonEnd, ErrorLoop> {
        let outcome = match self.prepare_wait() {
            Ok(wait_period) => {
                if let Some(notice) = notice {
                    // The channel has room for this single notice.
                    let _ = notice.send(Ok(()));
                }
                self.run_command(wait_period, signals, guard)
            }
            Err(errno) => {
                if let Some(notice) = notice {
                    let _ = notice.send(Err(errno));
                }
                Err(errno.into())
            }
        };
        self.close_all();
        let shared_value = Arc::clone(&self.shared_value);
        // The results ring closes before the notice, so whoever wakes up sees the end.
        drop(self);
        let _ = shared_value.alarm_client.wake();
        if let Some(consumer) = shared_value.consumer.get() {
            consumer.unpark();
        }
        outcome
    }

    /// Creates the `epoll` on the thread that will use it and registers the three descriptors.
    fn prepare_wait(&self) -> Result<WaitEpoll, Errno> {
        let wait_period = WaitEpoll::new_item()?;
        wait_period.add_to_end(self.connection.as_fd(), TOKEN_SOCKET, false)?;
        wait_period.add_to_end(&self.shared_value.alarm_loop, TOKEN_COMMANDS, false)?;
        wait_period.add_to_end(&self.clock, TOKEN_TIMEOUT, false)?;
        Ok(wait_period)
    }

    fn run_command(
        &mut self,
        mut wait_period: WaitEpoll,
        signals: &mut dyn FnMut(&MessageText<'_>),
        guard: &mut dyn FnMut() -> (Option<Instant>, bool),
    ) -> Result<ReasonEnd, ErrorLoop> {
        // The buffer is lent to the reception while the loop runs.
        let mut storage = std::mem::take(&mut self.storage);
        let mut reception = Reception::new_instance(&mut storage);
        reception
            .attach(&self.extra_data)
            .map_err(ErrorInput::from)?;
        let mut input_entry = InputConnection::new_instance(reception, self.descriptors_negotiated);
        self.iteration_loop(&mut wait_period, &mut input_entry, signals, guard)
    }

    fn iteration_loop(
        &mut self,
        wait_period: &mut WaitEpoll,
        input_entry: &mut InputConnection<'_>,
        signals: &mut dyn FnMut(&MessageText<'_>),
        guard: &mut dyn FnMut() -> (Option<Instant>, bool),
    ) -> Result<ReasonEnd, ErrorLoop> {
        let mut writing_assembled = false;
        let mut clock_armed: Option<Instant> = None;
        // Complete messages from authentication may have been left over.
        self.drain_contents(input_entry, signals)?;
        loop {
            self.expire_deadlines();
            if self.handle_commands() || self.shared_value.halt.load(Ordering::Acquire) {
                return Ok(ReasonEnd::Stopped);
            }
            if self.empty_output(wait_period, &mut writing_assembled)? == Output::ClosedState {
                return Ok(ReasonEnd::ConnectionClosed);
            }
            let (timeout_guard, halt) = guard();
            if halt {
                return Ok(ReasonEnd::Stopped);
            }
            self.assemble_clock(&mut clock_armed, timeout_guard)?;
            self.notify_results()?;
            if self.there_is_commands_before_of_sleep() {
                continue;
            }
            let events = wait_period.wait_until_ready(None)?;
            self.shared_value.sleeping.store(false, Ordering::SeqCst);
            for input_event in events {
                match input_event.token {
                    TOKEN_COMMANDS => {
                        self.shared_value.alarm_loop.consume()?;
                    }
                    TOKEN_TIMEOUT => {
                        self.clock.consume()?;
                        // The clock is one-shot: it must be armed again.
                        clock_armed = None;
                    }
                    TOKEN_SOCKET if input_event.reading || input_event.shutdown_or_error => {
                        if let Some(reason) = self.drain_socket(input_entry, signals)? {
                            return Ok(reason);
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    /// Serves the client's commands in the order they arrived. A call that does not fit in the
    /// output queue holds the ones after it, but no cancellation. Returns `true` if it must
    /// terminate.
    fn handle_commands(&mut self) -> bool {
        let must_end = self.take_commands();
        self.admit_waiting();
        must_end
    }

    fn take_commands(&mut self) -> bool {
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
    fn admit(&mut self, request: RequestSent) -> Option<RequestSent> {
        let RequestSent {
            serial,
            context,
            expiry,
            length,
            buffer_data,
        } = request;
        let destination = self
            .output_result
            .get_mut(self.ready_state..)
            .and_then(|free| free.get_mut(..length));
        let origin_state = buffer_data.get(..length);
        let (Some(destination), Some(origin_state)) = (destination, origin_state) else {
            return if self.ready_state == 0 || length > buffer_data.len() {
                // It would never fit: the client should never have sent it.
                self.deliver(serial, context, EndRequest::Denied, 0, buffer_data);
                None
            } else {
                Some(RequestSent {
                    serial,
                    context,
                    expiry,
                    length,
                    buffer_data,
                })
            };
        };
        destination.copy_from_slice(origin_state);
        match self.table.register_entry(
            serial,
            Load {
                context,
                buffer_data,
            },
            expiry,
        ) {
            Ok(()) => {
                self.note_queued(serial, length);
                if let Some(upper_bound) = expiry {
                    self.next_timeout = Some(
                        self.next_timeout
                            .map_or(upper_bound, |p| p.min(upper_bound)),
                    );
                }
            }
            Err(rejection) => {
                self.deliver(
                    serial,
                    rejection.loading.context,
                    EndRequest::Denied,
                    0,
                    rejection.loading.buffer_data,
                );
            }
        }
        None
    }

    /// Leaves the result of a request in the client's ring. The ring has room for all requests in
    /// flight, so it never fills; if the client left, the result is discarded.
    fn deliver(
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

    fn notify_results(&mut self) -> Result<(), ErrorLoop> {
        if self.results_new {
            self.results_new = false;
            self.shared_value.alarm_client.wake()?;
            if let Some(consumer) = self.shared_value.consumer.get() {
                consumer.unpark();
            }
        }
        Ok(())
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
    fn there_is_commands_before_of_sleep(&mut self) -> bool {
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

    /// Delivers every complete message received; each reply reaches the client before later signals.
    fn drain_contents(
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
                Err(error) if error.only_discard_a_message() => {}
                Err(error) => return Err(error.into()),
            }
        }
    }

    /// A first message that does not fit is skipped without being stored. A request whose reply it
    /// was ends as too long, and the rest goes on. Returns `true` if it skipped one.
    fn skip_exceeded(&mut self, input_entry: &mut InputConnection<'_>) -> Result<bool, ErrorLoop> {
        let Some(response) =
            input_entry.skip_first_exceeded(|header| header.and_then(classify_header))?
        else {
            return Ok(false);
        };
        if let Some((serial, _)) = response
            && let Some((loading, is_late)) = self.take_answered(serial)
        {
            self.deliver(
                serial,
                loading.context,
                if is_late {
                    EndRequest::Deadline
                } else {
                    EndRequest::OverLimit
                },
                0,
                loading.buffer_data,
            );
        }
        Ok(true)
    }

    fn dispatch(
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
    /// ends with `Cerrada` and returns its buffer.
    fn close_all(&mut self) {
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

/// The loop thread: to stop and join it. Dropping it stops and joins it.
pub struct ThreadLoop {
    threadlet: Option<JoinHandle<Result<ReasonEnd, ErrorLoop>>>,
    shared_value: Arc<Shared>,
}

impl ThreadLoop {
    /// Asks the loop to finish, without waiting for it. Pending requests end with
    /// [`FinPedido::Cerrada`]. It works even if the order ring is full.
    ///
    /// # Errors
    /// System error when waking the loop.
    pub fn halt(&self) -> Result<(), ErrorLoop> {
        self.shared_value.halt.store(true, Ordering::SeqCst);
        Ok(self.shared_value.alarm_loop.wake()?)
    }

    /// Waits for the loop to finish and returns why. It does not stop it: for that, use
    /// [`detener`](Self::detener) or `ClienteLazo::cerrar`.
    ///
    /// # Errors
    /// The error that ended the loop, or `HiloCaido` if it panicked.
    pub fn wait_until_ready(mut self) -> Result<ReasonEnd, ErrorLoop> {
        match self.threadlet.take() {
            Some(threadlet) => threadlet.join().map_err(|_| ErrorLoop::ThreadFallen)?,
            None => Err(ErrorLoop::ClosedState),
        }
    }

    /// Stops the loop and waits for it.
    ///
    /// # Errors
    /// The ones of [`detener`](Self::detener) and [`esperar`](Self::esperar).
    pub fn stop_and_wait(self) -> Result<ReasonEnd, ErrorLoop> {
        self.halt()?;
        self.wait_until_ready()
    }
}

impl Drop for ThreadLoop {
    fn drop(&mut self) {
        if let Some(threadlet) = self.threadlet.take() {
            self.shared_value.halt.store(true, Ordering::SeqCst);
            let _ = self.shared_value.alarm_loop.wake();
            let _ = threadlet.join();
        }
    }
}
