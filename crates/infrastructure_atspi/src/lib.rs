//! Generated proxies, connection and local mirror of the accessibility tree.

#![forbid(unsafe_code)]

pub mod application_latency;
pub mod applications;
pub mod batch;
pub mod batch_events;
pub mod bus_address;
pub mod cache;
pub mod collection_set;
pub mod deadline_adaptive;
pub mod event_channel;
pub mod event_discard;
pub mod event_filter;
pub mod event_list;
pub mod health;
pub mod input_event;
pub mod live_region;
pub mod mirror;
pub mod navigation_target;
pub mod property_table;
pub mod registration_events;
mod responses;
#[cfg(any(target_os = "linux", test))]
mod review_content;
pub mod states;
pub mod straight;
#[cfg(test)]
mod tests_common;
mod toolkit;
pub mod traversal_live;
pub mod variants;

#[cfg(target_os = "linux")]
pub mod access_path;
#[cfg(target_os = "linux")]
pub mod component_parts;
#[cfg(target_os = "linux")]
pub mod service;
#[cfg(target_os = "linux")]
pub mod service_reconnectable;
#[cfg(target_os = "linux")]
pub mod session;

// The generated code lives apart and is not edited by hand; its comments come from the reference.
// rustfmt skips it: the generator is the only source of its format.
#[rustfmt::skip]
#[allow(
    clippy::doc_markdown,
    clippy::missing_errors_doc,
    clippy::too_many_arguments
)]
pub mod generated;
