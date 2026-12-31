//! How the service is started, and why it can end.

use std::io;
use std::time::Instant;

use crate::repetition::ErrorRepetition;
use crate::{ConfigurationMonitor, ErrorMonitorKeyboard};
use concurrency::ErrorCreationRing;
use domain::PolicyCutoffKeyboard;
use thiserror::Error;

#[derive(Clone, Copy, Debug)]
pub struct ConfigurationServiceInput<'a> {
    pub direction_value: &'a str,
    pub monitor: ConfigurationMonitor,
    pub capacity_output: usize,
    pub policy_cutoff: PolicyCutoffKeyboard,
    pub limit_opening: Instant,
}

// Keeps the full error inline, same as Monitor, without boxing it on the heap.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Error)]
pub enum ErrorStartInput {
    #[error("entrada.anillo")]
    Ring(#[from] ErrorCreationRing),
    #[error("entrada.sistema")]
    Platform(#[from] io::Error),
    #[error("entrada.monitor")]
    Monitor(#[from] ErrorMonitorKeyboard),
    #[error("entrada.repeticion")]
    Repetition(#[from] ErrorRepetition),
}

impl ErrorStartInput {
    /// Whether the desktop runs a file that an update has replaced.
    #[must_use]
    pub fn desktop_updated(&self) -> bool {
        let Self::Monitor(error) = self else {
            return false;
        };
        let mut cause: Option<&(dyn std::error::Error + 'static)> = Some(error);
        while let Some(current) = cause {
            if matches!(
                current.downcast_ref(),
                Some(crate::ErrorIdentityCompositor::Replaced)
            ) {
                return true;
            }
            cause = current.source();
        }
        false
    }
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum ReasonEndInput {
    #[error("entrada.detenida")]
    Stop = 2,
    #[error("entrada.cola_llena")]
    QueueFull = 3,
    #[error("entrada.consumidor_desconectado")]
    ConsumerDisconnected = 4,
    #[error("entrada.monitor")]
    Monitor = 5,
    #[error("entrada.espera")]
    WaitState = 6,
    #[error("entrada.aviso")]
    Notice = 7,
    #[error("entrada.panico")]
    Panic = 8,
    #[error("entrada.repeticion")]
    Repetition = 9,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateInput {
    Starting,
    Executing,
    Complete(ReasonEndInput),
}

// The terminal failure of the input path reserves no memory to store its cause.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Error)]
pub enum DetailEndInput {
    #[error("entrada.monitor")]
    Monitor(#[source] ErrorMonitorKeyboard),
    #[error("entrada.sistema")]
    Platform(#[source] io::Error),
    #[error("entrada.repeticion")]
    Repetition(#[source] ErrorRepetition),
}
