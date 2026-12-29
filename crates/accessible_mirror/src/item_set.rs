//! The mirror: the tables of all applications and the global identifier index.

use domain::ObjectId;

use super::departures::Departures;
use super::document_collection::DocumentCollection;
use super::error::ErrorMirror;
use super::indices::IndexGlobal;
use super::table::{Shared, TableApplication};
use super::usage::ApplicationUsage;
use super::view::ApplicationId;

/// Path of an object that does not exist, used as the parent of an application's root.
pub const PATH_NULL: &str = "/org/a11y/atspi/null";
/// Path of the root of each application.
pub const PATH_ROOT: &str = "/org/a11y/atspi/accessible/root";

/// Mirror sizes. Everything is reserved when each application is registered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LimitsMirror {
    /// applications at once.
    pub applications: usize,
    /// Objects per application. When one arrives, the least used is evicted.
    pub objects_per_application: usize,
    /// Bytes of text per application. When one arrives, it is compacted and then evicted.
    pub bytes_arena: usize,
}

impl Default for LimitsMirror {
    fn default() -> Self {
        Self {
            applications: 64,
            objects_per_application: 16 * 1024,
            bytes_arena: 8 * 1024 * 1024,
        }
    }
}

/// The applications and their objects.
#[derive(Debug)]
pub struct Mirror {
    pub(super) document_collection: DocumentCollection,
    pub(super) limits: LimitsMirror,
    pub(super) shared_value: Shared,
    pub(super) tables: Vec<Option<TableApplication>>,
}

impl Mirror {
    /// Empty mirror.
    ///
    /// # Errors
    /// Limits at zero or that do not fit in 32 bits, or out of memory.
    pub fn new(limits: LimitsMirror) -> Result<Self, ErrorMirror> {
        let total = limits
            .applications
            .checked_mul(limits.objects_per_application)
            .and_then(|total| u32::try_from(total).ok());
        if limits.applications == 0
            || limits.applications > usize::from(u16::MAX)
            || limits.objects_per_application == 0
            || limits.bytes_arena == 0
            || total.is_none()
        {
            return Err(ErrorMirror::LimitsInvalid);
        }
        let mut tables = Vec::new();
        tables
            .try_reserve_exact(limits.applications)
            .map_err(|_| ErrorMirror::WithoutMemory)?;
        Ok(Self {
            document_collection: DocumentCollection::new(limits.applications)?,
            limits,
            shared_value: Shared {
                next_id: 1,
                global: IndexGlobal::new(limits.objects_per_application)?,
                departures: Departures::default(),
            },
            tables,
        })
    }

    /// The limits it was created with.
    #[must_use]
    pub const fn limits(&self) -> LimitsMirror {
        self.limits
    }

    pub(super) fn table_and_shared(
        &mut self,
        application_layer: ApplicationId,
    ) -> Option<(&mut TableApplication, &mut Shared)> {
        let Self {
            tables,
            shared_value,
            ..
        } = self;
        let table = tables.get_mut(usize::from(application_layer.0))?.as_mut()?;
        Some((table, shared_value))
    }

    // The table of an application.
    pub(super) fn table(&self, application_layer: ApplicationId) -> Option<&TableApplication> {
        self.tables.get(usize::from(application_layer.0))?.as_ref()
    }

    /// The number of the last object that came, which is lower than that of any other one to come.
    #[must_use]
    pub const fn newest_object(&self) -> u32 {
        self.shared_value.next_id.saturating_sub(1)
    }

    /// How full an application is, or `None` if it is not registered.
    #[must_use]
    pub fn usage(&self, application_layer: ApplicationId) -> Option<ApplicationUsage> {
        self.table(application_layer).map(TableApplication::usage)
    }

    /// Objects stored in total.
    #[must_use]
    pub fn objects(&self) -> usize {
        self.shared_value.global.len()
    }
}

/// Returns the immediate sibling if both positions are current and unambiguous.
#[must_use]
pub fn sibling_next(mirror: &Mirror, id: ObjectId) -> Option<ObjectId> {
    sibling_in_direction(mirror, id, 1)
}

/// Returns the immediate previous sibling if the positions are current and unambiguous.
#[must_use]
pub fn sibling_previous(mirror: &Mirror, id: ObjectId) -> Option<ObjectId> {
    sibling_in_direction(mirror, id, -1)
}

fn sibling_in_direction(mirror: &Mirror, id: ObjectId, difference: i32) -> Option<ObjectId> {
    let (_, table, item_position) = mirror.locate(id)?;
    let current_item = table.slot_index(item_position)?;
    let following = mirror
        .known_index(current_item)?
        .checked_add(difference)
        .filter(|item_index| *item_index >= 0)?;
    let mut candidates = table
        .slots()
        .map(|(_, slot_index)| slot_index)
        .filter(|slot_index| {
            slot_index.occupied()
                && slot_index.parent_node == current_item.parent_node
                && slot_index.item_index == following
                && !mirror.index_outdated(slot_index)
        });
    let sibling = candidates.next()?;
    if mirror.known_index(sibling).is_none() || candidates.next().is_some() {
        return None;
    }
    ObjectId::new(sibling.id)
}
