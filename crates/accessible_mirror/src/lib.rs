//! Local mirror of the accessibility tree: a copy in memory of what the applications say.
//!
//! It does not know the bus nor its messages. Whoever reads them gives it named changes and whole cards.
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

#![forbid(unsafe_code)]

mod applications;
mod apply;
mod arena;
pub mod attributes;
mod card;
mod change;
mod departures;
mod document_collection;
mod error;
mod geometry;
mod indexed_roles;
mod indices;
pub mod interfaces;
mod invalidation;
mod item_set;
mod late_changes;
pub mod live_attributes;
mod lookup;
pub mod navigation_target;
pub mod option_flags;
pub mod page_order;
mod search_query;
mod sibling_order;
mod table;
#[cfg(feature = "test_objects")]
pub mod test_objects;
mod usage;
mod view;
mod web_role;

pub use arena::{MAXIMUM_PATH, MAXIMUM_TEXT};
pub use card::ObjectCard;
pub use change::{Change, ChangeNotice, Effect, ObjectText};
pub use error::ErrorMirror;
pub use geometry::{Extents, ExtentsRevision};
pub use indexed_roles::INDEXED_ROLES;
pub use item_set::{LimitsMirror, Mirror, PATH_NULL, PATH_ROOT, sibling_next, sibling_previous};
pub use late_changes::Question;
pub use search_query::{EditorObject, PlanQuery, Property};
pub use usage::ApplicationUsage;
pub use view::{ApplicationId, ViewObject, can_request_children};
