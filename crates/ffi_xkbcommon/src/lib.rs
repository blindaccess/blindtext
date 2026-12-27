//! XKB translation from a self-contained map and a state supplied by the caller.
//!
//! Does not discover the active layout, does not observe compositor changes, and does not guarantee
//! that the masks obtained match those of another transport or library. Map compilation, its states
//! and the masks are prepared off the fast path. The queries do not allocate in Rust; the internal
//! C allocations require their own measurement. Resources stay on their thread and are released in
//! order: state, map, context, library.
#![allow(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]

#[cfg(target_os = "linux")]
mod api;
#[cfg(target_os = "linux")]
mod contracts;
#[cfg(target_os = "linux")]
mod current_status;
#[cfg(target_os = "linux")]
mod mapping;

#[cfg(target_os = "linux")]
pub use contracts::{
    CodeXkb, ErrorXkb, MAX_SYMBOLS_XKB, MasksLockXkb, StateModifiersXkb, TranslationXkb,
};
#[cfg(target_os = "linux")]
pub use current_status::StateXkb;
#[cfg(target_os = "linux")]
pub use mapping::MapXkb;

#[cfg(all(target_os = "linux", test))]
mod test_suite;
