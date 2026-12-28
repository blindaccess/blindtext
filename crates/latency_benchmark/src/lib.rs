//! Latency measurement binary. Percentile and stage calculation lives in `concurrencia::latencia`
//! (decision 0052) and is re-exported here for the measurement examples.

#![forbid(unsafe_code)]

pub mod confirmed_thread;

pub use concurrency::latency::{percentiles, stages};
