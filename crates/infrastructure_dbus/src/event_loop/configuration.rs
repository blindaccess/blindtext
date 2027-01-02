//! Sizes and errors of the loop.

use std::io;

use concurrency::ErrorCreationRing;
use ffi_linux::Errno;
use thiserror::Error;

use crate::connection_input::ErrorInput;
use crate::faults::ErrorCable;
use crate::request_table::ErrorRequests;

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
    /// Bytes of calls pending to send. It cannot be smaller than `bytes_message`.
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
    pub(super) fn validate_value(&self) -> Result<(), ErrorLoop> {
        let validates = self.requests > 0
            && self.orders > 0
            && self.bytes_message > 0
            && self.bytes_output >= self.bytes_message
            // without a whole fixed header nobody knows how much to skip
            && self.bytes_reception >= crate::LONG_HEADER_FIXED;
        if validates {
            Ok(())
        } else {
            Err(ErrorLoop::ConfigurationInvalidates)
        }
    }
}
