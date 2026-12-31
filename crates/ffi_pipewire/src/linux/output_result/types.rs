//! What an output is given and what it tells: its processor, its state and its failures.

use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use crate::linux::configuration::ConfigurationOutput;

/// Exclusive nonblocking, allocation-free receiver with interleaved left and right stereo samples.
pub trait ProcessAudio: Send + 'static {
    /// Number of samples per frame; existing mono implementations keep 1.
    fn channels(&self) -> u8 {
        1
    }
    /// DSP capacity in frames; by default it accepts the existing native maximum.
    fn maximum_frames(&self) -> usize {
        8192
    }
    /// Checked only before transferring the processor to RT. control keeps this independent
    /// counter; it never obtains `&P` while RT uses `&mut P`. The producer increments without
    /// resetting and control only reads; it supports modular wrap.
    fn counter_errors_callback(&self) -> Option<Arc<AtomicU64>> {
        None
    }
    fn execute_processing(&mut self, output_result: &mut [f32]);
    /// Whether what it gave last belongs to something that has been cut since. An output that
    /// still keeps a part of that block leaves it out.
    fn is_cut(&self) -> bool {
        false
    }
}

pub(super) fn check_processor<P: ProcessAudio>(
    config: ConfigurationOutput,
    processor: &P,
) -> Result<(), ErrorStream> {
    if config.channels != processor.channels() || config.maximum_frames > processor.maximum_frames()
    {
        return Err(ErrorStream::Configuration);
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateOutput {
    Connecting,
    Paused,
    Playing,
    ClosedItem,
    Error,
}

/// Cause of the failure, published from the callback and read by control.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureOutput {
    FormatDifferent,
    BufferNotWritable,
    Queue(i32),
    StateNative,
    QueueInvalidates(i32),
    Return(i32),
    Protocol,
    Panic,
    Bridge,
    Processor { faults: u64 },
}
impl FailureOutput {
    /// A remote failure uses the bounded reconnection policy.
    #[must_use]
    pub const fn recoverable(self) -> bool {
        match self {
            Self::FormatDifferent | Self::BufferNotWritable => true,
            Self::Queue(source_code) => source_code < 0 && source_code != -22,
            _ => false,
        }
    }
    /// The cause in one number that the callback can publish: which one it is in the high half, and
    /// the native code in the low one. The most serious cause has the greatest number.
    pub(super) fn source_code(self) -> u64 {
        let (kind, detail) = match self {
            Self::FormatDifferent => (1, 0),
            Self::BufferNotWritable => (2, 0),
            Self::Queue(source_code) => (3, source_code),
            Self::StateNative => (4, 0),
            Self::QueueInvalidates(source_code) => (5, source_code),
            Self::Return(source_code) => (6, source_code),
            Self::Protocol => (7, 0),
            Self::Panic => (8, 0),
            Self::Bridge => (9, 0),
            Self::Processor { .. } => (10, 0),
        };
        (kind << 32) | u64::from(detail.cast_unsigned())
    }

    /// The cause of a published number. The failures of the processor are counted apart.
    pub(super) fn of_code(source_code: u64) -> Option<Self> {
        let [a, b, c, d, ..] = source_code.to_le_bytes();
        let detail = i32::from_le_bytes([a, b, c, d]);
        Some(match source_code >> 32 {
            1 => Self::FormatDifferent,
            2 => Self::BufferNotWritable,
            3 => Self::Queue(detail),
            4 => Self::StateNative,
            5 => Self::QueueInvalidates(detail),
            6 => Self::Return(detail),
            7 => Self::Protocol,
            8 => Self::Panic,
            9 => Self::Bridge,
            _ => return None,
        })
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ErrorStream {
    #[error("pipewire.configuracion_salida")]
    Configuration,
    #[error("pipewire.configuracion_lazos_no_admitida")]
    ConfigurationLoops,
    #[error("pipewire.runtime_incompatible")]
    RuntimeIncompatible,
    #[error("pipewire.simbolo_salida")]
    Symbol(#[source] Arc<libloading::Error>),
    #[error("pipewire.creacion_salida")]
    Creation(#[source] std::io::Error),
    #[error("pipewire.lazo_salida: {0}")]
    ReaderLoop(#[from] crate::ErrorLoop),
    #[error("pipewire.operacion_salida: {0}")]
    Operation(i32),
    #[error("pipewire.barrera_no_disponible")]
    Obstacle,
    #[error("pipewire.flujo_no_disponible")]
    NoAvailable,
    #[error("pipewire.fallo_salida: {0:?}")]
    FailureOutput(FailureOutput),
    #[error("pipewire.errores_procesador: {faults}")]
    Processor { faults: u64 },
    #[error("pipewire.propiedad_no_aplicada")]
    PropertyNoApplied,
}

/// Creation error with the processor when it could recover without active callbacks. `None`
/// indicates quarantine: the native set keeps the processor.
#[derive(thiserror::Error)]
#[error("{error}")]
pub struct ErrorCreationOutput<P> {
    #[source]
    pub error: ErrorStream,
    pub processor: Option<P>,
}

impl<P> std::fmt::Debug for ErrorCreationOutput<P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ErrorCreacionSalida")
            .field("error", &self.error)
            .field("procesador_disponible", &self.processor.is_some())
            .finish()
    }
}

pub(super) fn error_creation<P>(error: ErrorStream, processor: P) -> ErrorCreationOutput<P> {
    ErrorCreationOutput {
        error,
        processor: Some(processor),
    }
}

pub(super) fn validate_processor<P: ProcessAudio>(
    config: ConfigurationOutput,
    processor: P,
) -> Result<P, ErrorCreationOutput<P>> {
    match check_processor(config, &processor) {
        Ok(()) => Ok(processor),
        Err(error) => Err(error_creation(error, processor)),
    }
}

/// Native `pw_time` snapshot without conversion; does not credit physical output. `rate_num` and
/// `rate_denom` correspond to `spa_fraction rate`.
#[repr(C)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct TimeOutput {
    pub now: i64,
    pub rate_num: u32,
    pub rate_denom: u32,
    pub ticks: u64,
    pub delay: i64,
    pub queued: u64,
    pub buffered: u64,
    pub queued_buffers: u32,
    pub avail_buffers: u32,
    pub size: u64,
}
