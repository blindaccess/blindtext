//! connection to a d-bus bus with its loop and requests that wait for the reply.
//!
//! serves for the session bus and for the accessibility bus. the loop runs on its own thread; this
//! piece is the client end: it builds the call in the request buffer, sends it and waits for the
//! reply with a deadline. it is only used when preparing the connection, never on the event path.

use std::time::{Duration, Instant};

use infrastructure_dbus::{
    ClientLoop, ConfigurationLoop, DataFields, DirectoryPath, EndRequest,
    ErrorAuthenticationConnection, ErrorCable, ErrorConnection, ErrorLoop, ErrorResponse,
    MessageText, MethodSignature, OrderBytes, RequestBus, ThreadLoop, Writer, WriterMessage,
};
use thiserror::Error;

use crate::batch::ArgumentsBatch;

mod open_resource;
mod wait_period;
pub(crate) use wait_period::RequestLoose;
mod batch;
pub(crate) use batch::BatchInFlight;
pub use batch::BatchSummary;
use batch::{ProgressBatch, Step, next_step};

/// bytes of each request's buffer: cap for the call and for the reply. `GetItems` of a large
/// application far exceeds the 16 KiB the loop brings by default; 1 MiB covers `LibreOffice Writer`
/// (843 KB) and `gnome-shell` (about 450 KB) with margin.
pub const BYTES_MESSAGE_SESSION: usize = 1024 * 1024;
// The buffer covers the measured GetItems of LibreOffice Writer with an eighth of margin.
const _: () = assert!(BYTES_MESSAGE_SESSION >= 843_372 + 843_372 / 8);
/// requests in flight at once. preparation is sequential, but a focus batch sends several requests
/// without waiting between one and the next.
pub const REQUESTS_SESSION: usize = 16;
/// bytes of each request's buffer on a direct connection: it does not carry `GetItems`.
pub const BYTES_MESSAGE_DIRECT: usize = 64 * 1024;
/// marks the context of loose requests.
const CONTEXT_LOOSE: u64 = 1 << 63;
/// bits of a batch's context that store the index of the request within it.
const BITS_INDEX_BATCH: u32 = 12;
/// cap on the requests of a batch, imposed by the context index bits.
pub const MAXIMUM_REQUESTS_BATCH: usize = (1 << BITS_INDEX_BATCH) - 1;
/// bytes of reception during authentication.
const BYTES_AUTHENTICATION: usize = 64 * 1024;

/// sizes of a session's loop.
#[must_use]
pub const fn configuration_loop_session() -> ConfigurationLoop {
    ConfigurationLoop {
        requests: REQUESTS_SESSION,
        orders: 64,
        bytes_message: BYTES_MESSAGE_SESSION,
        bytes_output: BYTES_MESSAGE_SESSION,
        bytes_reception: 2 * BYTES_MESSAGE_SESSION,
    }
}

/// sizes of the loop of a direct connection to an application.
#[must_use]
pub const fn configuration_loop_direct() -> ConfigurationLoop {
    ConfigurationLoop {
        requests: REQUESTS_SESSION,
        orders: 64,
        bytes_message: BYTES_MESSAGE_DIRECT,
        bytes_output: BYTES_MESSAGE_DIRECT,
        bytes_reception: 2 * BYTES_MESSAGE_DIRECT,
    }
}

/// how a connection is opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OptionsSession {
    /// sizes of the loop.
    pub event_loop: ConfigurationLoop,
    /// greet with `Hello`. a direct connection to an application has no bus: it is not greeted.
    pub greet: bool,
}

impl OptionsSession {
    /// a connection to a bus.
    #[must_use]
    pub const fn bus() -> Self {
        Self {
            event_loop: configuration_loop_session(),
            greet: true,
        }
    }

    /// a direct connection to an application.
    #[must_use]
    pub const fn straight() -> Self {
        Self {
            event_loop: configuration_loop_direct(),
            greet: false,
        }
    }
}

/// a method call of a batch.
#[derive(Clone, Copy, Debug)]
pub struct RequestBatch<'a> {
    /// destination bus name; `None` on a direct connection.
    pub destination: Option<&'a str>,
    pub file_path: &'a [u8],
    pub interface: &'a str,
    pub member: &'a str,
    pub call_arguments: ArgumentsBatch<'a>,
}

/// why an operation of the session failed.
#[derive(Debug, Error)]
pub enum ErrorSession {
    #[error("no hay dirección de bus: falta {0}")]
    WithoutDirection(&'static str),
    #[error("el bus devolvió una dirección vacía")]
    DirectionEmpties,
    #[error("no se pudo conectar: {0}")]
    Connection(#[from] ErrorConnection),
    #[error("no se pudo autenticar: {0}")]
    Authentication(#[from] ErrorAuthenticationConnection),
    #[error("falló el lazo: {0}")]
    ReaderLoop(#[from] ErrorLoop),
    #[error("mensaje inválido: {0}")]
    Cable(#[from] ErrorCable),
    #[error("respuesta inválida: {0}")]
    Response(#[from] ErrorResponse),
    #[error("el otro extremo contestó con el error {0}")]
    ErrorRemote(String),
    #[error("el pedido terminó sin respuesta: {0:?}")]
    WithoutResponse(EndRequest),
    #[error("la propiedad {0} no tiene el tipo esperado")]
    TypeUnexpected(&'static str),
    #[error("no se pudo leer el uid del proceso: {0}")]
    Uid(#[source] std::io::Error),
    #[error("el lote tiene más pedidos de los que caben en su contexto")]
    BatchLarge,
}

/// a connection with its loop.
pub struct SessionBus {
    threadlet: ThreadLoop,
    client: ClientLoop,
    name_unique: String,
    deadline: Duration,
    context: u64,
    /// last batch identifier handed out in this session.
    batch_next: u64,
}

impl SessionBus {
    /// the unique name the bus gave this connection; empty on a direct connection.
    #[must_use]
    pub fn name_unique(&self) -> &str {
        &self.name_unique
    }

    /// changes the deadline of the requests that follow.
    pub fn set_timeout(&mut self, deadline: Duration) {
        self.deadline = deadline;
    }

    /// calls a method of the d-bus bus itself (`AddMatch` and company) and waits for the reply.
    ///
    /// # Errors
    /// failure of the request, of the bus or of reading the reply.
    pub fn call_bus<R>(
        &mut self,
        submission: RequestBus<'_>,
        read_from: impl FnOnce(&MessageText<'_>) -> Result<R, ErrorSession>,
    ) -> Result<R, ErrorSession> {
        self.wait_until_ready(
            |client, context, deadline| {
                client.send_request(context, Some(deadline), |buffer_data, serial| {
                    submission
                        .author(buffer_data, OrderBytes::Small, serial)
                        .map(<[u8]>::len)
                })
            },
            read_from,
        )
    }

    /// calls a method of an object, writes its arguments and waits for the reply.
    ///
    /// `firma` is that of the call body. `leer` receives the reply message borrowed and returns an
    /// own result.
    ///
    /// # Errors
    /// failure of the request, remote error, expired deadline or invalid reading.
    #[allow(clippy::too_many_arguments)]
    pub fn invoke<R>(
        &mut self,
        destination: &str,
        file_path: &[u8],
        interface: &str,
        member: &str,
        signature: &[u8],
        author: impl FnOnce(&mut Writer<'_>) -> Result<(), ErrorCable>,
        read_from: impl FnOnce(&MessageText<'_>) -> Result<R, ErrorSession>,
    ) -> Result<R, ErrorSession> {
        self.call_to(
            Some(destination),
            file_path,
            interface,
            member,
            signature,
            author,
            read_from,
        )
    }

    /// same as [`llamar`](Self::invoke), with the destination optional: on a direct connection to
    /// an application there is no bus name.
    ///
    /// # Errors
    /// failure of the request, remote error, expired deadline or invalid reading.
    #[allow(clippy::too_many_arguments)]
    pub fn call_to<R>(
        &mut self,
        destination: Option<&str>,
        file_path: &[u8],
        interface: &str,
        member: &str,
        signature: &[u8],
        author: impl FnOnce(&mut Writer<'_>) -> Result<(), ErrorCable>,
        read_from: impl FnOnce(&MessageText<'_>) -> Result<R, ErrorSession>,
    ) -> Result<R, ErrorSession> {
        let file_path = DirectoryPath::new_instance(file_path)?;
        let signature = MethodSignature::new_instance(signature)?;
        self.wait_until_ready(
            |client, context, deadline| {
                client.send_request(context, Some(deadline), |buffer_data, serial| {
                    let data_fields = DataFields::call_method(
                        destination,
                        file_path,
                        interface,
                        member,
                        signature,
                    );
                    let mut correspondence = WriterMessage::call_method(
                        buffer_data,
                        OrderBytes::Small,
                        serial,
                        &data_fields,
                    )?;
                    author(correspondence.message_body())?;
                    correspondence.complete().map(<[u8]>::len)
                })
            },
            read_from,
        )
    }

    /// sends all the requests without waiting for one's reply before sending the next, and collects
    /// the replies as they arrive. `tratar` receives the request index, how it ended and the reply
    /// or d-bus error message.
    ///
    /// the whole batch has a deadline: what did not arrive in time counts as expired and the call
    /// returns anyway, with what did arrive already delivered to `tratar`. if not all fit in flight
    /// at once, it sends those that fit and continues with the rest as room frees up. on return no
    /// request is left in flight.
    ///
    /// # Errors
    /// the loop closed or a request could not be built. those already in flight are collected
    /// first.
    pub fn call_batch(
        &mut self,
        requests: &[RequestBatch<'_>],
        deadline: Duration,
        treat: impl FnMut(usize, EndRequest, &Result<MessageText<'_>, ErrorCable>),
    ) -> Result<BatchSummary, ErrorSession> {
        let upper_bound = Instant::now()
            .checked_add(deadline)
            .ok_or(ErrorLoop::TimeoutInvalid)?;
        let mut batch = self.start_batch(requests, deadline)?;
        let outcome = self.collect_batch_blocking(&mut batch, requests, upper_bound, treat);
        self.cancel_batch(&mut batch);
        outcome
    }

    fn collect_batch_blocking(
        &mut self,
        batch: &mut BatchInFlight,
        requests: &[RequestBatch<'_>],
        upper_bound: Instant,
        mut treat: impl FnMut(usize, EndRequest, &Result<MessageText<'_>, ErrorCable>),
    ) -> Result<BatchSummary, ErrorSession> {
        let margin = upper_bound
            .checked_add(Duration::from_secs(1))
            .ok_or(ErrorLoop::TimeoutInvalid)?;
        let mut summary = BatchSummary::default();
        let mut error: Option<ErrorSession> = None;
        loop {
            let remaining = upper_bound.saturating_duration_since(Instant::now());
            if error.is_none()
                && !remaining.is_zero()
                && let Err(failure) = self.continue_batch(batch, requests, remaining)
            {
                error = Some(failure);
            }
            let advance = self.collect_batch(batch, &mut treat)?;
            summary.replies_received += advance.replies_received;
            summary.expired_items += advance.expired_items;
            summary.failed_items += advance.failed_items;
            let step = next_step(batch, requests.len(), error.is_some(), remaining);
            if let Some(expired_items) = self.wait_if_does_missing(batch, step, margin, advance)? {
                summary.expired_items += expired_items;
                break;
            }
        }
        // what was not even sent for lack of time also expired
        summary.expired_items += requests.len().saturating_sub(batch.delivered_items());
        summary.delivered_items = batch.delivered_items();
        match error {
            Some(error) => Err(error),
            None => Ok(summary),
        }
    }

    fn wait_if_does_missing(
        &self,
        batch: &mut BatchInFlight,
        step: Step,
        margin: Instant,
        advance: ProgressBatch,
    ) -> Result<Option<usize>, ErrorSession> {
        match step {
            Step::Completed => Ok(Some(0)),
            Step::Follow => {
                // If another operation holds the slots, waiting here cannot free them.
                if advance == ProgressBatch::default()
                    && let Some(error) = batch.take_lock()
                {
                    return Err(error.into());
                }
                Ok(None)
            }
            Step::Wait if self.client.wait_results(margin)? => Ok(None),
            Step::Wait => Ok(Some(batch.in_flight())),
        }
    }

    /// stops the loop and waits for its thread.
    ///
    /// # Errors
    /// the loop ended with an error or its thread fell.
    pub fn shut(self) -> Result<(), ErrorSession> {
        let Self {
            threadlet, client, ..
        } = self;
        drop(client);
        threadlet.stop_and_wait()?;
        Ok(())
    }
}

fn write_request_batch(
    buffer_data: &mut [u8],
    serial: u32,
    request: &RequestBatch<'_>,
) -> Result<usize, ErrorCable> {
    let file_path = DirectoryPath::new_instance(request.file_path)?;
    let signature = MethodSignature::new_instance(request.call_arguments.signature())?;
    let data_fields = DataFields::call_method(
        request.destination,
        file_path,
        request.interface,
        request.member,
        signature,
    );
    let mut correspondence =
        WriterMessage::call_method(buffer_data, OrderBytes::Small, serial, &data_fields)?;
    request
        .call_arguments
        .author(correspondence.message_body())?;
    correspondence.complete().map(<[u8]>::len)
}

fn result_of_request<R>(
    end_point: EndRequest,
    correspondence: Result<MessageText<'_>, ErrorCable>,
    read_from: impl FnOnce(&MessageText<'_>) -> Result<R, ErrorSession>,
) -> Result<R, ErrorSession> {
    match end_point {
        EndRequest::Response => read_from(&correspondence?),
        EndRequest::ErrorRemote => {
            let correspondence = correspondence?;
            let object_name = correspondence
                .masthead()
                .data_fields
                .name_error
                .and_then(|object_name| object_name.spoken_text().ok())
                .unwrap_or("desconocido");
            Err(ErrorSession::ErrorRemote(object_name.to_owned()))
        }
        other_item => Err(ErrorSession::WithoutResponse(other_item)),
    }
}
