//! pure latency calculation over the marks: percentiles and duration per stage.
//!
//! lives alongside the marks ([`crate::Mark`]) because it needs nothing else: no dependency, no
//! clock, and no input or output. This way both the `blindtext diagnostics latency` command and
//! the `latency_benchmark` measurement binary can use it at once, without an upper layer depending on
//! the other. decision: `docs/decisiones/0052-calculo-de-latencia-en-concurrencia.md`.

#![forbid(unsafe_code)]

pub mod percentiles;
pub mod stages;
