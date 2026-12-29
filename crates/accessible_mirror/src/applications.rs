//! The applications that the mirror follows, each one with its own table.

use super::error::ErrorMirror;
use super::indices::IndexGlobal;
use super::item_set::Mirror;
use super::table::TableApplication;
use super::view::ApplicationId;

impl Mirror {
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

    /// Invalidates the data of the emitting application, or of all of them if unknown.
    pub fn invalidate_per_loss(&mut self, emitter: Option<&str>) {
        for table in self.tables.iter_mut().flatten() {
            if emitter.is_none_or(|bus| table.bus() == bus) {
                table.invalidate_per_loss();
            }
        }
        self.document_collection.invalidate_all();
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
        let table = TableApplication::new(bus, buffer_capacity, self.limits.bytes_arena, base)?;
        let id = u16::try_from(item_position).map_err(|_| ErrorMirror::TooManyApplications)?;
        match self.tables.get_mut(item_position) {
            Some(grid_cell) => *grid_cell = Some(table),
            None => self.tables.push(Some(table)),
        }
        Ok(ApplicationId(id))
    }

    /// The global index must reach for `active_regions` full applications.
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
        let mut new_item = IndexGlobal::new(entries)?;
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
}
