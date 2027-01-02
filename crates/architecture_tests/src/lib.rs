//! reads `cargo metadata` and fails if a dependency goes in the opposite direction.

#![forbid(unsafe_code)]

pub mod cleaner;
pub mod forbidden;
pub mod layers;
pub mod lexicon;
pub mod mentions;
pub mod model;
pub mod module_paths;
pub mod policy_unsafe;
pub mod reading;
pub mod report;
pub mod source_items;
pub mod violations;
