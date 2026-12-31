//! Why the monitor stopped or could not open.

use super::owner_names::ChangeOwnerInline;
use crate::identity::ErrorIdentityCompositor;
use crate::keyboard::ErrorEventKeyboard;
use crate::state_snapshot::ErrorCapacityShortcuts;
use crate::update_response::ErrorUpdateShortcuts;
use concurrency::ErrorCreationRing;
use infrastructure_dbus::{
    EndRequest, ErrorAuthenticationConnection, ErrorCable, ErrorConnection, ErrorLoop, ErrorOwner,
    ErrorResponse, ResponseRequestName,
};
use thiserror::Error;

/// Signal failure, copyable and stored only once by the callback.
#[allow(clippy::large_enum_variant)] // inline payload reserved before; no box in the input.
#[derive(Debug, Clone, Copy, Error)]
pub enum ErrorReceptionMonitor {
    #[error("teclado.evento")]
    EventValue(#[source] ErrorEventKeyboard),
    #[error("teclado.propietario_malformado")]
    Proprietor(#[source] ErrorOwner),
    #[error("teclado.nombre_propietario_invalido")]
    NameOwner(#[source] ErrorResponse),
    #[error("teclado.manager_cambio_propietario")]
    ChangeOwner(ChangeOwnerInline),
    #[error("teclado.eventos_desbordados")]
    Overflowed,
    #[error("teclado.receptor_cerrado")]
    ReceiverClosed,
    #[error("teclado.aviso")]
    Notice(#[source] ErrorShutdownMonitor),
}

/// Copyable detail of the close; keeps the class and errno without allocating in the callback.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("teclado.cierre: {class_kind:?} ({errno:?})")]
pub struct ErrorShutdownMonitor {
    pub class_kind: std::io::ErrorKind,
    pub errno: Option<i32>,
}

impl From<std::io::Error> for ErrorShutdownMonitor {
    fn from(error: std::io::Error) -> Self {
        Self {
            class_kind: error.kind(),
            errno: error.raw_os_error(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct FailureReceptionMonitor {
    pub(super) failure: ErrorReceptionMonitor,
    pub(super) close_out: Option<ErrorShutdownMonitor>,
}

impl FailureReceptionMonitor {
    pub(super) fn error(self) -> ErrorMonitorKeyboard {
        match self.close_out {
            Some(close_out) => ErrorMonitorKeyboard::ReceptionANDShutdown {
                failure: self.failure,
                close_out,
            },
            None => ErrorMonitorKeyboard::Reception(self.failure),
        }
    }
}

#[derive(Debug, Error)]
#[error("teclado.error_remoto: {object_name}")]
pub struct ErrorRemoteMonitor {
    pub object_name: String,
    pub spoken_text: Option<String>,
}

#[allow(clippy::large_enum_variant)] // keeps the failure, which can be copied, without reserving in the input.
#[derive(Debug, Error)]
pub enum ErrorMonitorKeyboard {
    #[error("teclado.capacidad_atajos")]
    CapacityShortcuts(#[from] ErrorCapacityShortcuts),
    #[error("teclado.actualizacion")]
    Update {
        #[source]
        failure: ErrorUpdateShortcuts,
        close_out: Option<ErrorShutdownMonitor>,
    },
    #[error("teclado.envio_actualizacion")]
    SendingUpdate {
        #[source]
        source_object: ErrorLoop,
        close_out: Option<ErrorShutdownMonitor>,
    },
    #[error("teclado.configuracion")]
    Configuration,
    #[error("teclado.uid")]
    Uid(#[source] std::io::Error),
    #[error("teclado.identidad_compositor: {source_object}")]
    IdentityCompositor {
        #[source]
        source_object: ErrorIdentityCompositor,
        close_out: Option<ErrorShutdownMonitor>,
    },
    #[error("teclado.conexion")]
    Connection(#[from] ErrorConnection),
    #[error("teclado.autenticacion")]
    Authentication(#[from] ErrorAuthenticationConnection),
    #[error("teclado.anillo")]
    Ring(#[from] ErrorCreationRing),
    #[error("teclado.lazo")]
    ReaderLoop(#[from] ErrorLoop),
    #[error("teclado.cable")]
    Cable(#[from] ErrorCable),
    #[error("teclado.respuesta")]
    Response(#[from] ErrorResponse),
    #[error("teclado.ocupado")]
    Busy,
    #[error("teclado.request_name_inesperado: {0:?}")]
    NameUnexpected(ResponseRequestName),
    #[error("teclado.manager_ausente")]
    ManagerAbsent(#[source] ErrorRemoteMonitor),
    /// The target does not offer `WatchKeyboard` in this opening; it is not a permanent detection.
    #[error("teclado.monitor_no_disponible")]
    MonitorNoAvailable(#[source] ErrorRemoteMonitor),
    #[error("teclado.remitente_respuesta_inesperado")]
    SenderResponseUnexpected,
    #[error("teclado.remoto")]
    Remote(#[source] ErrorRemoteMonitor),
    #[error("teclado.plazo")]
    Deadline,
    #[error("teclado.captura_vencida: {close_out:?}")]
    CaptureExpired {
        #[source]
        close_out: Option<ErrorShutdownMonitor>,
    },
    #[error("teclado.cerrado")]
    ClosedState,
    #[error("teclado.pedido_terminado: {0:?}")]
    EndRequest(EndRequest),
    #[error("teclado.recepcion")]
    Reception(#[source] ErrorReceptionMonitor),
    #[error("teclado.recepcion_y_cierre")]
    ReceptionANDShutdown {
        #[source]
        failure: ErrorReceptionMonitor,
        close_out: ErrorShutdownMonitor,
    },
    #[error("teclado.detencion")]
    Stopping {
        failure: ErrorReceptionMonitor,
        close_out: Option<ErrorShutdownMonitor>,
        #[source]
        source_object: ErrorLoop,
    },
}

#[derive(Debug, Clone, Copy)]
pub(super) struct FailureUpdateMonitor {
    pub(super) failure: ErrorUpdateShortcuts,
    pub(super) close_out: Option<ErrorShutdownMonitor>,
}

impl FailureUpdateMonitor {
    pub(super) fn new(
        failure: &ErrorUpdateShortcuts,
        shut: impl FnOnce() -> std::io::Result<()>,
    ) -> Self {
        // Requests close before the owner publishes the local diagnostic.
        let close_out = shut().err().map(ErrorShutdownMonitor::from);
        Self {
            failure: *failure,
            close_out,
        }
    }

    pub(super) fn error(self) -> ErrorMonitorKeyboard {
        ErrorMonitorKeyboard::Update {
            failure: self.failure,
            close_out: self.close_out,
        }
    }
}
