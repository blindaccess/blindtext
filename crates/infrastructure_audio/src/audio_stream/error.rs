//! configuration and operation errors of the stream.

use concurrency::ErrorCreationRing;

/// configuration and operation errors of the stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ErrorStreamAudio {
    #[error("audio.tamano_bloque_invalido")]
    SizeBlockInvalid,
    #[error("audio.duracion_fundido_invalida")]
    DurationFadeInvalidates,
    #[error("audio.anillo")]
    Ring(#[from] ErrorCreationRing),
    #[error("audio.generacion_agotada")]
    GenerationExhausted,
    #[error("audio.generacion_obsoleta")]
    GenerationObsolete,
    #[error("audio.generacion_no_preparada")]
    GenerationNoPrepared,
    #[error("audio.consumidor_desconectado")]
    ConsumerDisconnected,
    #[error("audio.muestra_no_finita")]
    SampleNoFinite,
    #[error("audio.adelanto_invalido")]
    LeadInvalid,
}
