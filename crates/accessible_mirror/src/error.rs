//! Local mirror errors.

use thiserror::Error;

/// Why the mirror could not do something.
#[derive(Clone, Copy, Debug, Error, PartialEq, Eq)]
pub enum ErrorMirror {
    #[error("no hay memoria")]
    WithoutMemory,
    #[error("la arena de textos de la aplicación está llena")]
    ArenaFull,
    #[error("ya no quedan identificadores de objeto")]
    IdentifiersExhausted,
    #[error("la aplicación no está registrada en el espejo")]
    ApplicationUnknown,
    #[error("hay demasiadas aplicaciones")]
    TooManyApplications,
    #[error("límites inválidos")]
    LimitsInvalid,
    #[error("no queda espacio y nada se puede expulsar")]
    WithoutSpace,
    #[error("la ruta del objeto es demasiado larga")]
    PathTooLong,
}
