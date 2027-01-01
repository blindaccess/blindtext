//! Technical catalog failures that do not publish paths or backend content.
use std::collections::TryReserveError;
use std::str::Utf8Error;

use thiserror::Error;

/// Affected technical field; it never contains text obtained from voice files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldCatalogVoices {
    Voices,
    Name,
    Identifier,
    Languages,
    LabelLanguage,
}

/// Stable codes for consumers that must not interpret the error text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeErrorCatalogVoices {
    NullValue,
    Blank,
    Limit,
    WithoutTermination,
    Utf8,
    Reserve,
    QueryPreviousFailed,
}

#[derive(Debug, Error)]
pub enum ErrorCatalogVoices {
    #[error("espeak.catalogo.consulta_anterior_fallida")]
    QueryPreviousFailed,
    #[error("espeak.catalogo.nulo: {field:?}")]
    NullValue { field: FieldCatalogVoices },
    #[error("espeak.catalogo.vacio: {field:?}")]
    Blank { field: FieldCatalogVoices },
    #[error("espeak.catalogo.limite: {field:?}, máximo {greatest}")]
    Limit {
        field: FieldCatalogVoices,
        greatest: usize,
    },
    #[error("espeak.catalogo.sin_terminacion: {field:?}")]
    WithoutTermination { field: FieldCatalogVoices },
    #[error("espeak.catalogo.utf8: {field:?}")]
    Utf8 {
        field: FieldCatalogVoices,
        #[source]
        source_object: Utf8Error,
    },
    #[error("espeak.catalogo.reserva: {field:?}")]
    Reserve {
        field: FieldCatalogVoices,
        #[source]
        source_object: TryReserveError,
    },
}

impl ErrorCatalogVoices {
    #[must_use]
    pub fn source_code(&self) -> CodeErrorCatalogVoices {
        match self {
            Self::QueryPreviousFailed => CodeErrorCatalogVoices::QueryPreviousFailed,
            Self::NullValue { .. } => CodeErrorCatalogVoices::NullValue,
            Self::Blank { .. } => CodeErrorCatalogVoices::Blank,
            Self::Limit { .. } => CodeErrorCatalogVoices::Limit,
            Self::WithoutTermination { .. } => CodeErrorCatalogVoices::WithoutTermination,
            Self::Utf8 { .. } => CodeErrorCatalogVoices::Utf8,
            Self::Reserve { .. } => CodeErrorCatalogVoices::Reserve,
        }
    }
}
