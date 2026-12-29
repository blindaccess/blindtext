//! Latency measurement binary. Percentile and stage calculation lives in `concurrency::latency`
//! (decision 0052) and is re-exported here for the measurement examples.

#![forbid(unsafe_code)]

pub mod confirmed_thread;

pub use concurrency::latency::{percentiles, stages};
