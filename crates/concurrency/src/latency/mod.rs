//! pure latency calculation over the marks: percentiles and duration per stage.
//!
//! lives alongside the marks ([`crate::Marca`]) because it needs nothing else: no dependency, no
//! clock, and no input or output. This way both the `blindtext diagnostico latencia` command and
//! the `banco_latencia` measurement binary can use it at once, without an upper layer depending on
//! the other. decision: `docs/decisiones/0052-calculo-de-latencia-en-concurrencia.md`.

#![forbid(unsafe_code)]

pub mod percentiles;
pub mod stages;
