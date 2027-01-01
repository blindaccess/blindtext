//! Typed contract between the Python adapter and the syntax analyzer.
use serde::{Deserialize, Serialize};

/// A file and the explicit scope decisions for analyzing it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub file_path: String,
    pub code: String,
    pub is_productive: bool,
    #[serde(rename = "glosario")]
    pub glossary: Vec<String>,
}

/// A violation, with the keys of the frozen list, identified by rule, file and stable symbol.
#[derive(Serialize)]
pub struct Finding {
    #[serde(rename = "regla")]
    pub rule: String,
    #[serde(rename = "archivo")]
    pub file: String,
    #[serde(rename = "sujeto")]
    pub subject: String,
    #[serde(rename = "medida")]
    pub measure: usize,
    #[serde(rename = "tope")]
    pub limit: usize,
    #[serde(rename = "linea")]
    pub line: usize,
}

/// A canonical body for detecting exact duplication without using the original text.
#[derive(Serialize)]
pub struct Function {
    #[serde(rename = "archivo")]
    pub file: String,
    #[serde(rename = "sujeto")]
    pub subject: String,
    #[serde(rename = "linea")]
    pub line: usize,
    pub body: String,
    pub tokens: usize,
}

/// Full result of the analysis of a batch of sources.
#[derive(Serialize)]
pub struct Output {
    #[serde(rename = "protocolo")]
    pub protocol: u8,
    #[serde(rename = "hallazgos")]
    pub findings: Vec<Finding>,
    #[serde(rename = "funciones")]
    pub functions: Vec<Function>,
}
