//! The mirror: the tables of all applications and the global identifier index.

use domain::{ObjectId, StateSet};

use super::attributes::{Attributes, Relations};
#[cfg(target_os = "linux")]
use super::document_collection::DocumentCollection;
use super::error::ErrorMirror;
use super::indices::IndexGlobal;
use super::interfaces::Interfaces;
use super::table::{Field, Shared, StatisticsTable, TableApplication, UNKNOWN, option_flags};
use super::view::{ApplicationId, ViewObject};
use super::web_role;

/// Path of an object that does not exist, used as the parent of an application's root.
pub const PATH_NULL: &str = "/org/a11y/atspi/null";
/// Path of the root of each application.
pub const PATH_ROOT: &str = "/org/a11y/atspi/accessible/root";

/// Mirror sizes. Everything is reserved when each application is registered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LimitsMirror {
    /// aplicaciones a la vez.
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
    #[cfg(target_os = "linux")]
    pub(super) document_collection: DocumentCollection,
    limits: LimitsMirror,
    shared_value: Shared,
    tables: Vec<Option<TableApplication>>,
    /// How many questions have been numbered.
    pub(super) questions: u32,
}

impl Mirror {
    /// Empty mirror.
    ///
    /// # Errors
    /// Limits at zero or that do not fit in 32 bits, or out of memory.
    pub fn new_item(limits: LimitsMirror) -> Result<Self, ErrorMirror> {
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
            #[cfg(target_os = "linux")]
            document_collection: DocumentCollection::new_item(limits.applications)?,
            limits,
            shared_value: Shared {
                next_id: 1,
                global: IndexGlobal::new_item(limits.objects_per_application)?,
            },
            tables,
            questions: 0,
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

    /// The table of an application.
    #[must_use]
    pub fn table(&self, application_layer: ApplicationId) -> Option<&TableApplication> {
        self.tables.get(usize::from(application_layer.0))?.as_ref()
    }

    /// The application registered with that bus name.
    #[must_use]
    pub fn application_layer(&self, bus: &str) -> Option<ApplicationId> {
        let item_position = self
            .tables
            .iter()
            .position(|table| table.as_ref().is_some_and(|t| t.bus() == bus))?;
        u16::try_from(item_position).ok().map(ApplicationId)
    }

    /// The registered applications and their bus name.
    pub fn applications(&self) -> impl Iterator<Item = (ApplicationId, &str)> {
        self.tables
            .iter()
            .enumerate()
            .filter_map(|(item_position, t)| {
                let id = u16::try_from(item_position).ok().map(ApplicationId)?;
                t.as_ref().map(|t| (id, t.bus()))
            })
    }

    // The number of the last object that came, which is lower than that of any other one to come.
    #[cfg(target_os = "linux")]
    pub(crate) const fn newest_object(&self) -> u32 {
        self.shared_value.next_id.saturating_sub(1)
    }

    /// Invalidates the data of the emitting application, or of all of them if unknown.
    #[cfg(any(target_os = "linux", test))]
    pub(crate) fn invalidate_per_loss(&mut self, emitter: Option<&str>) {
        for table in self.tables.iter_mut().flatten() {
            if emitter.is_none_or(|bus| table.bus() == bus) {
                table.invalidate_per_loss();
            }
        }
        #[cfg(target_os = "linux")]
        self.document_collection.invalidate_all();
    }

    /// Eviction and compaction counters of an application.
    #[must_use]
    pub fn summary_statistics(&self, application_layer: ApplicationId) -> Option<StatisticsTable> {
        self.table(application_layer)
            .map(TableApplication::summary_statistics)
    }

    /// Registers an application and reserves its table. If it was already there, returns the
    /// existing one.
    ///
    /// Reserves memory: this is the moment to detect the application, not the moment to apply an
    /// event.
    ///
    /// # Errors
    /// Too many applications or out of memory.
    pub fn register_application(&mut self, bus: &str) -> Result<ApplicationId, ErrorMirror> {
        if let Some(existing_state) = self.application_layer(bus) {
            return Ok(existing_state);
        }
        let item_position = match self.tables.iter().position(Option::is_none) {
            Some(free) => free,
            None if self.tables.len() < self.limits.applications => self.tables.len(),
            None => return Err(ErrorMirror::TooManyApplications),
        };
        let active_regions = self.tables.iter().flatten().count().saturating_add(1);
        self.ensure_global(active_regions)?;
        let buffer_capacity = self.limits.objects_per_application;
        let base = item_position
            .checked_mul(buffer_capacity)
            .and_then(|base| u32::try_from(base).ok())
            .ok_or(ErrorMirror::LimitsInvalid)?;
        let table =
            TableApplication::new_instance(bus, buffer_capacity, self.limits.bytes_arena, base)?;
        let id = u16::try_from(item_position).map_err(|_| ErrorMirror::TooManyApplications)?;
        match self.tables.get_mut(item_position) {
            Some(grid_cell) => *grid_cell = Some(table),
            None => self.tables.push(Some(table)),
        }
        Ok(ApplicationId(id))
    }

    /// The global index must reach for `vivas` full applications.
    fn ensure_global(&mut self, active_regions: usize) -> Result<(), ErrorMirror> {
        let necessary_entries = active_regions.saturating_mul(self.limits.objects_per_application);
        if self.shared_value.global.buffer_capacity() >= necessary_entries {
            return Ok(());
        }
        // It grows to double what is needed, so as not to rebuild for each new application.
        let entries = necessary_entries
            .saturating_mul(2)
            .min(
                self.limits
                    .applications
                    .saturating_mul(self.limits.objects_per_application),
            )
            .max(necessary_entries);
        let mut new_item = IndexGlobal::new_item(entries)?;
        for table in self.tables.iter().flatten() {
            for (item_position, slot_index) in table.slots().filter(|(_, r)| r.occupied()) {
                if !new_item.insert_item(slot_index.id, table.destination_global(item_position)) {
                    return Err(ErrorMirror::WithoutSpace);
                }
            }
        }
        self.shared_value.global = new_item;
        Ok(())
    }

    /// Removes an application and all its objects. Returns `true` if it was there.
    pub fn remove_application(&mut self, bus: &str) -> bool {
        let Some(application_layer) = self.application_layer(bus) else {
            return false;
        };
        #[cfg(target_os = "linux")]
        self.document_collection.invalidate(application_layer);
        let Self {
            tables,
            shared_value,
            ..
        } = self;
        if let Some(grid_cell) = tables.get_mut(usize::from(application_layer.0))
            && let Some(table) = grid_cell.take()
        {
            table.remove_of_global(shared_value);
        }
        true
    }

    /// Objects stored in total.
    #[must_use]
    pub fn objects(&self) -> usize {
        self.shared_value.global.len()
    }

    /// The identifier of an object by its bus name and its path.
    #[must_use]
    pub fn id_de(&self, bus: &str, file_path: &str) -> Option<ObjectId> {
        let table = self.table(self.application_layer(bus)?)?;
        let slot_index = table.look_up(file_path)?;
        ObjectId::new_item(table.slot_index(slot_index)?.id)
    }

    /// Where an object is: its application and its slot.
    pub(super) fn locate(&self, id: ObjectId) -> Option<(ApplicationId, &TableApplication, u32)> {
        let destination = self.shared_value.global.look_up(id.input_value())?;
        let buffer_capacity = u32::try_from(self.limits.objects_per_application).ok()?;
        let application_layer =
            ApplicationId(u16::try_from(destination.checked_div(buffer_capacity)?).ok()?);
        let slot_index = destination.checked_rem(buffer_capacity)?;
        let table = self.table(application_layer)?;
        // The identifier must remain the one of the slot.
        (table.slot_index(slot_index)?.id == id.input_value()).then_some((
            application_layer,
            table,
            slot_index,
        ))
    }

    /// The application an object belongs to.
    #[must_use]
    pub fn application_of(&self, id: ObjectId) -> Option<ApplicationId> {
        self.locate(id)
            .map(|(application_layer, _, _)| application_layer)
    }

    /// Bus name and path of an object.
    #[must_use]
    pub fn reference(&self, id: ObjectId) -> Option<(&str, &str)> {
        let (_, table, slot_index) = self.locate(id)?;
        Some((
            table.bus(),
            table.spoken_text(slot_index, Field::DirectoryPath)?,
        ))
    }

    /// The data of an object, or `None` if it is not there or only its path is known. Marks the
    /// object as used, so that eviction respects it.
    #[must_use]
    pub fn accessible_object(&self, id: ObjectId) -> Option<ViewObject<'_>> {
        let (application_layer, table, item_position) = self.locate(id)?;
        let r = table.slot_index(item_position)?;
        if r.has(option_flags::MARKER) {
            return None;
        }
        r.usage_text.set(true);
        let outdated = u16::from(self.index_outdated(r)) * option_flags::OBSOLETE_INDEX;
        Some(ViewObject {
            id,
            application_layer,
            role: web_role::presented_role(r.role, table.bytes(item_position, Field::Attributes)),
            states: StateSet::desde_bits(r.states),
            object_name: table.arena().spoken_text(r.object_name),
            details: table.arena().spoken_text(r.details),
            parent_node: ObjectId::new_item(r.parent_node),
            amount_children: u32::try_from(r.children)
                .ok()
                .filter(|_| r.children != UNKNOWN),
            index_in_parent: u32::try_from(r.item_index)
                .ok()
                .filter(|_| r.item_index != UNKNOWN),
            interfaces: Interfaces::desde_bits(r.interfaces),
            option_flags: r.option_flags | outdated,
        })
    }

    /// The known objects of an application, without the placeholders.
    pub fn objects_of(
        &self,
        application_layer: ApplicationId,
    ) -> impl Iterator<Item = ViewObject<'_>> {
        self.table(application_layer)
            .into_iter()
            .flat_map(move |table| {
                table
                    .slots()
                    .filter(|(_, slot_index)| slot_index.occupied())
                    .filter_map(move |(_, slot_index)| {
                        self.accessible_object(ObjectId::new_item(slot_index.id)?)
                    })
            })
    }

    /// Attributes of the object, if they were already requested.
    #[must_use]
    pub fn attributes(&self, id: ObjectId) -> Option<Attributes<'_>> {
        let (_, table, slot_index) = self.locate(id)?;
        table
            .bytes(slot_index, Field::Attributes)
            .map(Attributes::new_entries)
    }

    /// Relations of the object, if they were already requested.
    #[must_use]
    pub fn relations(&self, id: ObjectId) -> Option<Relations<'_>> {
        let (_, table, slot_index) = self.locate(id)?;
        table
            .bytes(slot_index, Field::Relations)
            .map(Relations::new_items)
    }

    /// `false` if the object manages its descendants (`ATSPI_STATE_MANAGES_DESCENDANTS`): asking it
    /// for its children can create thousands of objects at once in virtual tables and trees. An
    /// unknown object is not queried either.
    #[must_use]
    pub fn can_query_children(&self, id: ObjectId) -> bool {
        let states = self
            .accessible_object(id)
            .filter(|view| !view.defunct() && !view.obsolete(option_flags::OBSOLETE_STATES))
            .map(|view| view.states);
        crate::states::can_request_children(states)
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
    ObjectId::new_item(sibling.id)
}
