//! Typed contract between the Python adapter and the syntax analyzer.
use serde::{Deserialize, Serialize};

/// A file and the explicit scope decisions for analyzing it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fuente {
    pub file_path: String,
    pub codigo: String,
    pub productivo: bool,
    pub glosario: Vec<String>,
}

/// A violation identified by rule, file and stable symbol.
#[derive(Serialize)]
pub struct Hallazgo {
    pub regla: String,
    pub archivo: String,
    pub sujeto: String,
    pub medida: usize,
    pub tope: usize,
    pub linea: usize,
}

/// A canonical body for detecting exact duplication without using the original text.
#[derive(Serialize)]
pub struct Funcion {
    pub archivo: String,
    pub sujeto: String,
    pub linea: usize,
    pub cuerpo: String,
    pub tokens: usize,
}

/// Full result of the analysis of a batch of sources.
#[derive(Serialize)]
pub struct Salida {
    pub protocolo: u8,
    pub hallazgos: Vec<Hallazgo>,
    pub funciones: Vec<Funcion>,
}
