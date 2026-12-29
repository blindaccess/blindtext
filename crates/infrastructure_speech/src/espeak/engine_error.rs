//! Errors shared by the reader's voice engines.

use concurrency::ErrorCreationRing;
use ffi_espeak::ErrorEspeak;
use thiserror::Error;

use super::FailureSynthesis;

#[derive(Debug, Error)]
pub enum ErrorEngineSpeech {
    #[error("voz.configuracion")]
    Configuration,
    #[error("voz.anillo")]
    Ring(#[source] ErrorCreationRing),
    #[error("voz.hilo")]
    Strand(#[source] std::io::Error),
    #[error("voz.texto_largo")]
    TextLong,
    #[error("voz.texto_con_nul")]
    TextWithNul,
    #[error("voz.nombre_tecla_vacio")]
    NameKeyEmpty,
    #[error("voz.cola_llena")]
    QueueFull,
    #[error("voz.ocupado")]
    Busy,
    #[error("voz.identificadores_agotados")]
    IdentifiersExhausted,
    /// Recoverable failure of an announcement; the engine and the other orders stay alive.
    #[error("voz.anuncio_descartado: {id}")]
    AnnouncementDiscarded { id: u64 },
    #[error("voz.anuncio_fallido: {id}")]
    AnnouncementFailed {
        id: u64,
        #[source]
        source_object: ErrorEspeak,
    },
    #[error("voz.anuncio_piper: {id}")]
    AnnouncementPiper {
        id: u64,
        #[source]
        source_object: Box<crate::piper_engine::ErrorPiperEngine>,
    },
    #[error("voz.anuncio_rhvoice: {id}")]
    AnnouncementRhvoice {
        id: u64,
        #[source]
        source_object: ffi_rhvoice::ErrorRhvoice,
    },
    #[error("voz.rhvoice")]
    Rhvoice(#[source] ffi_rhvoice::ErrorRhvoice),
    #[error("voz.anuncio_ipa: {id}")]
    AnnouncementIpa {
        id: u64,
        #[source]
        source_object: crate::ErrorPhonemes,
    },
    #[error("voz.ajuste_fallido: {submission}")]
    SettingFailed { submission: u64 },
    #[error("voz.fallo_ajuste: {submission}")]
    FailureSetting {
        submission: u64,
        #[source]
        source_object: ErrorEspeak,
    },
    #[error("voz.sintesis")]
    Synthesis(#[source] FailureSynthesis),
    #[error("voz.desconectado")]
    Disconnected,
    #[error("voz.arranque")]
    Startup(#[source] std::sync::mpsc::RecvTimeoutError),
    #[error("voz.protocolo")]
    Protocol,
    #[error("voz.generacion_agotada")]
    GenerationExhausted,
    #[error("voz.solicitud_ajuste_invalida")]
    RequestSettingInvalidates,
}

#[cfg(target_os = "linux")]
impl From<ErrorEngineSpeech> for application_layer::SpeechRefusal {
    // Tell the reader what it can do about it, and keep the cause of a failure.
    fn from(error: ErrorEngineSpeech) -> Self {
        match error {
            ErrorEngineSpeech::QueueFull => Self::NoRoom,
            ErrorEngineSpeech::TextLong | ErrorEngineSpeech::TextWithNul => Self::Unsayable,
            error => Self::Failed(Box::new(error)),
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod test_suite {
    use application_layer::SpeechRefusal;

    use super::*;

    // Only a full queue is worth waiting for, and a broken engine keeps the reason.
    #[test]
    fn each_error_tells_what_can_be_done() {
        let refusal = |error: ErrorEngineSpeech| SpeechRefusal::from(error);
        assert!(matches!(
            refusal(ErrorEngineSpeech::QueueFull),
            SpeechRefusal::NoRoom
        ));
        for error in [ErrorEngineSpeech::TextLong, ErrorEngineSpeech::TextWithNul] {
            assert!(matches!(refusal(error), SpeechRefusal::Unsayable));
        }
        let failed = refusal(ErrorEngineSpeech::Disconnected);
        assert!(matches!(failed, SpeechRefusal::Failed(_)));
        assert_eq!(failed.to_string(), "voz.desconectado");
    }
}
