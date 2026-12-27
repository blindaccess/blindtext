//! Technical errors of the cycle and of the operational health of the engine.
use std::ffi::c_int;

use thiserror::Error;

use super::{ENCODING_UNKNOWN, ResultSynthesis};

/// PCM sentinel failure; it does not by itself identify which voice data is missing.
#[derive(Debug, Error)]
pub enum ErrorHealthPcmEspeak {
    #[error("espeak.salud_pcm.sin_muestras")]
    WithoutSamples,
    #[error("espeak.salud_pcm.silencioso")]
    PcmSilent,
    #[error("espeak.salud_pcm.limite_muestras: máximo {greatest}")]
    LimitSamples { greatest: u64 },
    #[error("espeak.salud_pcm.sintesis_no_terminada: {outcome:?}")]
    SynthesisNoFinished { outcome: ResultSynthesis },
    /// `source()` exposes `Box<ErrorEspeak>` and keeps operation, state and classification.
    #[error("espeak.salud_pcm.sintesis: {source_object}")]
    Synthesis {
        #[source]
        source_object: Box<ErrorEspeak>,
    },
}

#[derive(Debug, Error)]
pub enum ErrorEspeak {
    /// The preparation stage keeps the cause without allowing it to be treated as a request, nor
    /// recovers an engine not yet delivered to the caller.
    #[error("espeak.salud_preparacion: {0}")]
    HealthPreparation(#[from] ErrorHealthPcmEspeak),
    #[error("espeak.identidad_recuperacion: {0}")]
    IdentityRecovery(#[source] super::ErrorIdentitySpeechEspeak),
    /// The recovery guard failed: the partial state does not allow another attempt.
    #[error("espeak.salud_recuperacion: {0}")]
    HealthRecovery(#[source] ErrorHealthPcmEspeak),
    #[error("espeak: ciclo ya reclamado")]
    CycleClaimed,
    #[error("espeak: error de carga")]
    LibraryCollection(#[from] libloading::Error),
    #[error("espeak: {operation}: estado {current_status}")]
    State {
        operation: &'static str,
        current_status: c_int,
    },
    #[error("espeak: frecuencia inválida: {0}")]
    Frequency(c_int),
    /// The output chunk requested from `espeak_ng_InitializeOutput` is outside 10 to 60 ms.
    #[error("espeak: trozo de salida fuera de rango: {0}")]
    AudioChunk(u32),
    #[error("espeak: valor fuera de rango para {parameter}: {input_value}")]
    Parameter {
        parameter: &'static str,
        input_value: c_int,
    },
    #[error("espeak: callback con muestras inválidas")]
    SamplesInvalid,
    #[error("espeak: pánico en receptor")]
    PanicReceiver,
    #[error("espeak: síntesis reentrante")]
    Reentry,
    #[error("espeak: nombre de tecla vacío o utf8 inválido")]
    NameKeyInvalid,
    #[error("espeak: síntesis de carácter no disponible")]
    CharacterNoAvailable,
    #[error("espeak: texto para fonemas inválido o demasiado largo")]
    TextPhonemesInvalid,
    #[error("espeak.fonemas.terminador_no_disponible")]
    TerminatorNoAvailable,
    #[error("espeak: fonemización cancelada")]
    PhonemizationCancelled,
    #[error("espeak: destino de fonemas insuficiente")]
    DestinationPhonemesInsufficient,
    #[error("espeak: respuesta o avance de fonemas inválido")]
    PhonemesInvalid,
    #[error("espeak: detención sin causa identificada")]
    StoppingUnexpected,
    #[error("espeak.recuperacion: {origin_state}; {recovery}")]
    Recovery {
        origin_state: Box<Self>,
        #[source]
        recovery: Box<Self>,
    },
}

impl ErrorEspeak {
    /// the failure does not invalidate the engine state once the c call has concluded.
    #[must_use]
    pub fn is_of_request(&self) -> bool {
        matches!(
            self,
            Self::Parameter { .. }
                | Self::NameKeyInvalid
                | Self::CharacterNoAvailable
                | Self::TerminatorNoAvailable
                | Self::TextPhonemesInvalid
                | Self::DestinationPhonemesInsufficient
                | Self::PhonemizationCancelled
                | Self::PanicReceiver
                | Self::State {
                    operation: "sintetizar" | "sintetizar_tecla" | "sintetizar_caracter",
                    current_status: ENCODING_UNKNOWN
                }
        )
    }

    /// protocol or construction errors have no demonstrated repair.
    #[must_use]
    pub fn allows_restore(&self) -> bool {
        match self {
            Self::StoppingUnexpected => true,
            Self::State {
                operation: "sintetizar" | "sintetizar_tecla" | "sintetizar_caracter",
                current_status,
            } => matches!(
                current_status,
                0x1000_04ff | 0x1000_05ff | 0x1000_03ff | 0x1000_09ff
            ),
            Self::State {
                operation: "cancelar" | "velocidad" | "tono" | "volumen",
                current_status,
            } => matches!(current_status, 12 | 22 | 0x1000_04ff),
            _ => false,
        }
    }
}

pub(super) fn inspect_state(
    operation: &'static str,
    current_status: c_int,
) -> Result<(), ErrorEspeak> {
    if current_status == 0 {
        Ok(())
    } else {
        Err(ErrorEspeak::State {
            operation,
            current_status,
        })
    }
}
