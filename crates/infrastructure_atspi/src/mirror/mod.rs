//! Local mirror of the accessibility tree.
//!
//! One table per application, with no per-object pointers. The mirror answers without leaving the
//! process: it is filled with `Cache.GetItems` and kept up to date with events, and whatever an
//! event does not carry is marked as stale. See `docs/plan/f06-espejo-local-del-arbol.md`.
//!
//! - Object identifiers are global across applications, never zero, and never recycled: a slot may
//!   be reused, the identifier may not. They are not an index into the arena.
//! - The table of each application is reserved in full when it is registered. Applying an event
//!   does not reserve memory, except for new texts in the arena.
//! - The per-application limit is enforced by evicting the least used.

pub mod arena;
pub mod attributes;
mod departures;
#[cfg(target_os = "linux")]
mod document_collection;
mod error;
pub mod events;
mod geometry;
pub mod indices;
pub mod interfaces;
#[cfg(target_os = "linux")]
mod invalidation;
mod item_set;
mod late_changes;
mod load_data;
pub mod search_query;
mod sibling_order;
pub mod table;
mod view;
mod web_role;

pub use arena::MAXIMUM_PATH;
pub use error::ErrorMirror;
pub use events::Effect;
pub use geometry::Extents;
#[cfg(target_os = "linux")]
pub(crate) use geometry::ExtentsRevision;
#[cfg(target_os = "linux")]
pub(crate) use item_set::PATH_NULL;
pub use item_set::{LimitsMirror, Mirror, sibling_next, sibling_previous};
pub use late_changes::Question;
pub use load_data::SummaryLoad;
pub use search_query::{EditorObject, PlanQuery};
pub use view::{ApplicationId, ViewObject};
