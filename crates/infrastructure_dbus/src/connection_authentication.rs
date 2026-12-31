//! D-Bus authentication over a non-blocking unix connection.

use std::io;
use std::time::Instant;

use thiserror::Error;

use crate::authentication::{
    ClientAuthentication, LONG_MAXIMUM_LINE, LONG_OUTPUT_AUTHENTICATION, Progress, ReasonFails,
    StateAuthentication,
};
use crate::connection::{ConnectionUnix, ErrorConnection};
use crate::direction_value::decode_guid;
use crate::faults::ErrorCable;
use crate::reception::{ErrorReception, Reception};

/// Errors when authenticating a D-Bus connection.
#[derive(Debug, Error)]
pub enum ErrorAuthenticationConnection {
    #[error("falló una operación del socket: {0}")]
    Platform(#[source] io::Error),
    #[error("se agotó el plazo absoluto de autenticación")]
    TimeoutExhausted,
    #[error("el servidor cerró la conexión durante la autenticación")]
    EndOfConnection,
    #[error("el socket aceptó cero bytes al enviar una respuesta")]
    WritingWithoutProgress,
    #[error("el estado interno produjo un rango inválido")]
    StateInternal,
    #[error("el búfer de entrada de autenticación se agotó")]
    BufferExhausted,
    #[error("el servidor terminó la autenticación con el motivo {0:?}")]
    AuthenticationFailed(ReasonFails),
    #[error("el guid recibido no es un guid d-bus válido")]
    GuidInvalid,
    #[error("el guid del servidor no coincide con la dirección")]
    GuidNoMatches,
    #[error(transparent)]
    Connection(#[from] ErrorConnection),
    #[error(transparent)]
    Protocol(#[from] ErrorCable),
    #[error(transparent)]
    Reception(#[from] ErrorReception),
}

/// Completes `EXTERNAL`, the optional descriptor negotiation, and `BEGIN`.
///
/// Uses fixed buffers on the stack. Each read and write keeps its partial progress; data that
/// follows the end of authentication in the same read is passed to `receiver`.
///
/// # Errors
/// Returns socket, protocol, reception or deadline errors. `EAGAIN` waits for availability and
/// `EINTR` retries; end of stream before the protocol completes returns `EndOfConnection`. If the
/// address declared a GUID, the server must deliver the same GUID in its `OK`.
pub fn authenticate_connection(
    connection: &mut ConnectionUnix,
    uid: u32,
    negotiate_descriptors: bool,
    receiver: &mut Reception<'_>,
    upper_bound: Instant,
) -> Result<bool, ErrorAuthenticationConnection> {
    ensure_timeout(upper_bound)?;
    confirm_connection(connection, upper_bound)?;
    let client = ClientAuthentication::new(uid, negotiate_descriptors);
    let mut conversation = Conversation::start(connection, client, upper_bound)?;
    loop {
        let advance = conversation.advance()?;
        if let StateAuthentication::Finished { descriptors } = advance.current_status {
            conversation.finish(advance.written_items, receiver)?;
            return Ok(descriptors);
        }
        conversation.send(advance.written_items)?;
        if advance.consumed_values == 0 {
            conversation.read_more()?;
        }
    }
}

/// The exchange of lines with the server, with its fixed buffers.
struct Conversation<'a> {
    connection: &'a ConnectionUnix,
    client: ClientAuthentication,
    upper_bound: Instant,
    output: [u8; LONG_OUTPUT_AUTHENTICATION],
    input: [u8; LONG_MAXIMUM_LINE.saturating_add(2)],
    /// Bytes of `input` that were not consumed yet.
    long_input: usize,
}

impl<'a> Conversation<'a> {
    /// Sends the greeting.
    fn start(
        connection: &'a ConnectionUnix,
        client: ClientAuthentication,
        upper_bound: Instant,
    ) -> Result<Self, ErrorAuthenticationConnection> {
        let mut conversation = Self {
            connection,
            client,
            upper_bound,
            output: [0; LONG_OUTPUT_AUTHENTICATION],
            input: [0; LONG_MAXIMUM_LINE.saturating_add(2)],
            long_input: 0,
        };
        let greeting = conversation.client.launch(&mut conversation.output)?;
        conversation.send(greeting.written_items)?;
        Ok(conversation)
    }

    /// Gives the client what arrived and takes out of the buffer what it consumed.
    fn advance(&mut self) -> Result<Progress, ErrorAuthenticationConnection> {
        ensure_timeout(self.upper_bound)?;
        let pending = self
            .input
            .get(..self.long_input)
            .ok_or(ErrorAuthenticationConnection::StateInternal)?;
        let advance = self.client.receive(pending, &mut self.output)?;
        if advance.consumed_values > self.long_input {
            return Err(ErrorAuthenticationConnection::StateInternal);
        }
        self.input
            .copy_within(advance.consumed_values..self.long_input, 0);
        self.long_input = self.long_input.saturating_sub(advance.consumed_values);
        match advance.current_status {
            StateAuthentication::FailedAttempt(reason) => {
                Err(ErrorAuthenticationConnection::AuthenticationFailed(reason))
            }
            _ => Ok(advance),
        }
    }

    /// Sends the start of the output buffer.
    fn send(&self, length: usize) -> Result<(), ErrorAuthenticationConnection> {
        let reply = self
            .output
            .get(..length)
            .ok_or(ErrorAuthenticationConnection::StateInternal)?;
        send_all(self.connection, reply, self.upper_bound)
    }

    /// Checks the server, sends the last line and passes on what came after its own.
    fn finish(
        &self,
        length: usize,
        receiver: &mut Reception<'_>,
    ) -> Result<(), ErrorAuthenticationConnection> {
        verify_guid(self.connection, &self.client)?;
        self.send(length)?;
        let rest = self
            .input
            .get(..self.long_input)
            .ok_or(ErrorAuthenticationConnection::StateInternal)?;
        receiver.attach(rest)?;
        ensure_timeout(self.upper_bound)
    }

    /// Reads once into the free part of the buffer, or waits until there is something to read.
    fn read_more(&mut self) -> Result<(), ErrorAuthenticationConnection> {
        ensure_timeout(self.upper_bound)?;
        let space = self
            .input
            .get_mut(self.long_input..)
            .ok_or(ErrorAuthenticationConnection::StateInternal)?;
        if space.is_empty() {
            return Err(ErrorAuthenticationConnection::BufferExhausted);
        }
        match ffi_linux::receive_bytes(self.connection.as_fd(), space) {
            Ok(0) => Err(ErrorAuthenticationConnection::EndOfConnection),
            Ok(quantity) => {
                self.long_input = self.long_input.saturating_add(quantity);
                Ok(())
            }
            Err(errno) => wait_after(
                self.connection,
                io::Error::from_raw_os_error(errno.raw_os_error()),
                ffi_linux::InterestSocket::Reading,
                self.upper_bound,
            ),
        }
    }
}

fn confirm_connection(
    connection: &mut ConnectionUnix,
    upper_bound: Instant,
) -> Result<(), ErrorAuthenticationConnection> {
    while !connection.is_connected() {
        wait_until_ready(connection, ffi_linux::InterestSocket::Writing, upper_bound)?;
        ensure_timeout(upper_bound)?;
        connection.confirm_connection()?;
    }
    Ok(())
}

fn send_all(
    connection: &ConnectionUnix,
    mut project_data: &[u8],
    upper_bound: Instant,
) -> Result<(), ErrorAuthenticationConnection> {
    while !project_data.is_empty() {
        ensure_timeout(upper_bound)?;
        match ffi_linux::send_bytes(connection.as_fd(), project_data) {
            Ok(0) => return Err(ErrorAuthenticationConnection::WritingWithoutProgress),
            Ok(quantity) => {
                project_data = project_data
                    .get(quantity..)
                    .ok_or(ErrorAuthenticationConnection::StateInternal)?;
            }
            Err(errno) => wait_after(
                connection,
                io::Error::from_raw_os_error(errno.raw_os_error()),
                ffi_linux::InterestSocket::Writing,
                upper_bound,
            )?,
        }
    }
    Ok(())
}

/// Waits if the socket was not ready, retries if a signal interrupted, and fails otherwise.
fn wait_after(
    connection: &ConnectionUnix,
    error: io::Error,
    interest: ffi_linux::InterestSocket,
    upper_bound: Instant,
) -> Result<(), ErrorAuthenticationConnection> {
    match error.kind() {
        io::ErrorKind::Interrupted => Ok(()),
        io::ErrorKind::WouldBlock => wait_until_ready(connection, interest, upper_bound),
        _ => Err(socket_error(error)),
    }
}

fn wait_until_ready(
    connection: &ConnectionUnix,
    interest: ffi_linux::InterestSocket,
    upper_bound: Instant,
) -> Result<(), ErrorAuthenticationConnection> {
    ensure_timeout(upper_bound)?;
    ffi_linux::wait_socket(connection.as_fd(), interest, upper_bound)
        .map_err(|errno| socket_error(io::Error::from_raw_os_error(errno.raw_os_error())))
}

fn ensure_timeout(upper_bound: Instant) -> Result<(), ErrorAuthenticationConnection> {
    if Instant::now() >= upper_bound {
        Err(ErrorAuthenticationConnection::TimeoutExhausted)
    } else {
        Ok(())
    }
}

fn socket_error(error: io::Error) -> ErrorAuthenticationConnection {
    if error.kind() == io::ErrorKind::TimedOut {
        ErrorAuthenticationConnection::TimeoutExhausted
    } else {
        ErrorAuthenticationConnection::Platform(error)
    }
}

fn verify_guid(
    connection: &ConnectionUnix,
    client: &ClientAuthentication,
) -> Result<(), ErrorAuthenticationConnection> {
    let Some(anticipated) = connection.guid_expected() else {
        return Ok(());
    };
    let encoded = client
        .guid()
        .ok_or(ErrorAuthenticationConnection::GuidInvalid)?;
    let spoken_text =
        std::str::from_utf8(encoded).map_err(|_| ErrorAuthenticationConnection::GuidInvalid)?;
    let delivered_value =
        decode_guid(spoken_text).map_err(|_| ErrorAuthenticationConnection::GuidInvalid)?;
    if delivered_value == anticipated {
        Ok(())
    } else {
        Err(ErrorAuthenticationConnection::GuidNoMatches)
    }
}

#[cfg(all(test, target_os = "linux"))]
mod test_suite;
