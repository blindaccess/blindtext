//! Why the output could not be recovered.

use ffi_pipewire::{ErrorStream, FailureOutput};

#[derive(Debug, thiserror::Error)]
pub enum ErrorRecovery {
    #[error("audio.politica_recuperacion_invalida")]
    PolicyInvalidates,
    #[error("audio.reloj_recuperacion_invalido")]
    ClockInvalid,
    #[error("audio.plazo_recuperacion_agotado")]
    TimeoutExhausted,
    #[error("audio.intentos_recuperacion_agotados")]
    AttemptsExhausted,
    #[error("audio.fallos_salida_persistentes: {cause:?}")]
    FailuresPersistent { cause: Option<FailureOutput> },
    #[error("audio.procesador_no_recuperable")]
    ProcessorNoRecoverable,
    #[error("audio.procesador_en_cuarentena: {0}")]
    Quarantine(#[source] ErrorStream),
    #[error(transparent)]
    Backend(#[from] ErrorStream),
}

/// The error that tells a failure of the output.
pub(super) fn error_failure(cause: FailureOutput) -> ErrorStream {
    match cause {
        FailureOutput::Processor { faults } => ErrorStream::Processor { faults },
        another_item => ErrorStream::FailureOutput(another_item),
    }
}

/// The error of a failure that another connection does not fix.
pub(super) fn irreparable(cause: Option<FailureOutput>) -> Option<ErrorRecovery> {
    cause
        .filter(|cause| !cause.recoverable())
        .map(|cause| error_failure(cause).into())
}
