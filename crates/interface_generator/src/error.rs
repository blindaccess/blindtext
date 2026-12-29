//! XML reader errors.

use std::fmt;

/// Failures reading an introspection XML.
#[derive(Debug, PartialEq, Eq)]
pub enum ErrorReader {
    /// The text ends before a construct is closed.
    EndUnexpected(&'static str),
    /// Malformed attribute in the indicated tag.
    AttributeInvalid(String),
    /// Closing tag that does not match the open one.
    ShutdownUnexpected(String),
    /// a mandatory attribute is missing.
    MissingAttribute {
        element: &'static str,
        attribute_field: &'static str,
    },
    /// Attribute value not allowed.
    ValueInvalid {
        attribute_field: &'static str,
        input_value: String,
    },
    /// Element out of place.
    ElementOutsideOfPlace(String),
    /// Some tags were left unclosed.
    WithoutClose(String),
}

impl fmt::Display for ErrorReader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EndUnexpected(expected) => write!(f, "el xml termina dentro de {expected}"),
            Self::AttributeInvalid(accessible_label) => {
                write!(f, "atributo mal formado en la etiqueta {accessible_label}")
            }
            Self::ShutdownUnexpected(object_name) => {
                write!(f, "cierre inesperado de la etiqueta {object_name}")
            }
            Self::MissingAttribute {
                element,
                attribute_field,
            } => {
                write!(
                    f,
                    "al elemento {element} le falta el atributo {attribute_field}"
                )
            }
            Self::ValueInvalid {
                attribute_field,
                input_value,
            } => {
                write!(
                    f,
                    "valor no permitido {input_value:?} en el atributo {attribute_field}"
                )
            }
            Self::ElementOutsideOfPlace(object_name) => {
                write!(f, "el elemento {object_name} esta fuera de lugar")
            }
            Self::WithoutClose(object_name) => write!(f, "la etiqueta {object_name} no se cierra"),
        }
    }
}

impl std::error::Error for ErrorReader {}
