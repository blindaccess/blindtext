//! Connection loop: a dedicated thread, `hilo_bus`, that waits with `epoll` on the socket, the
//! client's commands (`eventfd`) and the nearest deadline (`timerfd`).
//!
//! The loop thread is the only owner of the request table, the socket and the buffers. The client
//! ([`ClientLoop`]) shares no state with it: it leaves commands (send, cancel, close) in a
//! single-producer, single-consumer ring, and the loop returns the results through another. Nobody
//! takes locks or allocates memory per request: the table, each request's buffers, the output queue
//! and the rings are created once, with fixed capacity.
//!
//! The loop sends what is pending (with `EPOLLOUT` if the socket does not accept everything), reads
//! with [`InputConnection`], matches the replies with the table, and delivers signals to a function
//! of the caller, on its own thread, without copying them and before decoding their body.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::SyncSender;
use std::time::Instant;

use concurrency::{Consumer, Producer, create_ring};
use ffi_linux::{ClockTimeout, Errno, EventReady, WaitEpoll};

use crate::connection::ConnectionUnix;
use crate::connection_input::{ErrorInput, InputConnection};
use crate::loop_channels::{Order, RequestSent, ResultLoop, Shared};
use crate::loop_client::ClientLoop;
use crate::masthead::MessageText;
use crate::reception::Reception;
use crate::request_table::TableRequests;

// Route opt-in method replies through the socket's output buffer.
mod commands;
mod configuration;
mod deadlines;
mod delivery;
mod incoming_methods;
mod launch;
mod left_out;
mod outgoing;
mod socket_drain;
mod thread;

pub use configuration::{ConfigurationLoop, ErrorLoop};
pub use incoming_methods::MethodResponder;
pub use thread::ThreadLoop;

const TOKEN_SOCKET: u64 = 0;
const TOKEN_COMMANDS: u64 = 1;
const TOKEN_TIMEOUT: u64 = 2;

/// Why the loop ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReasonEnd {
    /// Someone stopped it: a close command, [`ThreadLoop::halt`], or the client being dropped.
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

/// What the loop asked the kernel to watch besides reading.
#[derive(Default)]
struct Armed {
    writing: bool,
    clock: Option<Instant>,
}

/// The loop, ready to run with [`execute`](Self::ejecutar) on the current thread, or on its own
/// thread with [`fire`](Self::lanzar).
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
    /// Calls written and still unsent: they occupy `output_result[..ready_state]`.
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
    /// `connection` must be authenticated. `input_entry` is the reception from that authentication: it
    /// may carry leftover bytes, which the loop delivers first.
    ///
    /// # Errors
    /// Invalid configuration, insufficient memory, or a system error when creating the descriptors.
    pub fn new(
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
        let shared_value = Arc::new(Shared::new()?);
        let client = ClientLoop::new(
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
            clock: ClockTimeout::new()?,
            table: TableRequests::new(configuration.requests)?,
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
    /// `signals` receives each incoming signal borrowed from the receive buffer, without copying
    /// and with its body already validated, on the loop thread. **It must not block or wait**:
    /// while it runs, the loop does not send, does not read and does not complete requests. It must
    /// not panic either: the thread would end and the pending requests would be closed. If it needs
    /// long work, it must hand it to another thread through a ring. Incoming method calls, and the
    /// descriptors they carry, are discarded.
    ///
    /// # Errors
    /// The errors of [`new`](Self::nuevo), failure to create the thread, or a system error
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
    /// with `ClientLoop::wake_guard`.
    /// # Errors
    /// The same errors as `fire`.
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
        let (event_loop, client) = Self::new(configuration, connection, input_entry)?;
        Ok((event_loop.start(signals, guard)?, client))
    }

    /// Runs the loop on the current thread until it stops or the connection is closed. The usual
    /// choice is [`fire`](Self::lanzar); this is for when the caller already has the thread, and
    /// for measuring. `signals` has the same rules as in `fire`: it must not block.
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
        let wait_period = WaitEpoll::new()?;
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
        let mut reception = Reception::new(&mut storage);
        reception
            .attach(&self.extra_data)
            .map_err(ErrorInput::from)?;
        let mut input_entry = InputConnection::new(reception, self.descriptors_negotiated);
        self.iteration_loop(&mut wait_period, &mut input_entry, signals, guard)
    }

    fn iteration_loop(
        &mut self,
        wait_period: &mut WaitEpoll,
        input_entry: &mut InputConnection<'_>,
        signals: &mut dyn FnMut(&MessageText<'_>),
        guard: &mut dyn FnMut() -> (Option<Instant>, bool),
    ) -> Result<ReasonEnd, ErrorLoop> {
        let mut armed = Armed::default();
        // Complete messages from authentication may have been left over.
        self.drain_contents(input_entry, signals)?;
        loop {
            if let Some(reason) = self.prepare_turn(wait_period, &mut armed, guard)? {
                return Ok(reason);
            }
            if self.there_is_commands_before_of_sleep() {
                continue;
            }
            let events = wait_period.wait_until_ready(None)?;
            self.shared_value.sleeping.store(false, Ordering::SeqCst);
            for event in events {
                if let Some(reason) = self.serve_event(*event, &mut armed, input_entry, signals)? {
                    return Ok(reason);
                }
            }
        }
    }

    /// Does all there is to do before waiting. Returns why the loop has to end, if it has to.
    fn prepare_turn(
        &mut self,
        wait_period: &WaitEpoll,
        armed: &mut Armed,
        guard: &mut dyn FnMut() -> (Option<Instant>, bool),
    ) -> Result<Option<ReasonEnd>, ErrorLoop> {
        self.expire_deadlines();
        if self.handle_commands() || self.shared_value.halt.load(Ordering::Acquire) {
            return Ok(Some(ReasonEnd::Stopped));
        }
        if self.empty_output(wait_period, &mut armed.writing)? == Output::ClosedState {
            return Ok(Some(ReasonEnd::ConnectionClosed));
        }
        let (timeout_guard, halt) = guard();
        if halt {
            return Ok(Some(ReasonEnd::Stopped));
        }
        self.assemble_clock(&mut armed.clock, timeout_guard)?;
        self.notify_results()?;
        Ok(None)
    }

    /// Serves one ready descriptor. Returns why the loop has to end, if it has to.
    fn serve_event(
        &mut self,
        event: EventReady,
        armed: &mut Armed,
        input_entry: &mut InputConnection<'_>,
        signals: &mut dyn FnMut(&MessageText<'_>),
    ) -> Result<Option<ReasonEnd>, ErrorLoop> {
        match event.token {
            TOKEN_COMMANDS => {
                self.shared_value.alarm_loop.consume()?;
            }
            TOKEN_TIMEOUT => {
                self.clock.consume()?;
                // The clock is one-shot: it must be armed again.
                armed.clock = None;
            }
            TOKEN_SOCKET if event.reading || event.shutdown_or_error => {
                return self.drain_socket(input_entry, signals);
            }
            _ => {}
        }
        Ok(None)
    }
}
