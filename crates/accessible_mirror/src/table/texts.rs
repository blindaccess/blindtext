//! The texts of the objects of an application, in an arena that is compacted when it is full.

use super::{ErrorMirror, Field, Shared, TableApplication, TextContent};

impl TableApplication {
    /// Rewrites the arena with only the live texts.
    fn compact(&mut self) -> Result<(), ErrorMirror> {
        let mut new_instance = self.arena.empties_for_compact()?;
        for r in self.slots.iter_mut().filter(|r| r.occupied()) {
            for spoken_text in r.texts() {
                // Live content fits by construction; if something failed, the data is left as
                // unknown.
                *spoken_text = new_instance
                    .copy_of(&self.arena, *spoken_text)
                    .unwrap_or(TextContent::ABSENT);
            }
        }
        self.arena = new_instance;
        self.summary_statistics.compactions = self.summary_statistics.compactions.saturating_add(1);
        Ok(())
    }

    fn field_mut(&mut self, slot_index: u32, data_field: Field) -> Option<&mut TextContent> {
        let r = self.slots.get_mut(slot_index as usize)?;
        Some(match data_field {
            Field::DirectoryPath => &mut r.file_path,
            Field::Name => &mut r.object_name,
            Field::Description => &mut r.details,
            Field::Attributes => &mut r.attributes,
            Field::Relations => &mut r.relations,
        })
    }

    /// Stores a text in a field. Reuses the previous place if the new one fits; otherwise appends
    /// to the arena, compacting and evicting the least used when it reaches the limit.
    ///
    /// # Errors
    /// [`ErrorMirror::WithoutSpace`] if not even evicting is enough.
    pub(crate) fn place_text(
        &mut self,
        slot_index: u32,
        data_field: Field,
        project_data: &[u8],
        shared_value: &mut Shared,
    ) -> Result<(), ErrorMirror> {
        self.store((slot_index, data_field), project_data, None, shared_value)
    }

    // Keep a text without evicting its own object nor the protected one.
    pub(super) fn store(
        &mut self,
        (slot_index, data_field): (u32, Field),
        project_data: &[u8],
        protected: Option<u32>,
        shared_value: &mut Shared,
    ) -> Result<(), ErrorMirror> {
        let kept = [Some(slot_index), protected];
        let previous = *self
            .field_mut(slot_index, data_field)
            .ok_or(ErrorMirror::WithoutSpace)?;
        if let Some(spoken_text) = self.arena.rewrite(previous, project_data) {
            self.assign(slot_index, data_field, spoken_text);
            return Ok(());
        }
        let mut attempts_of_eviction = 0_u32;
        loop {
            match self.arena.add_to_end(project_data) {
                Ok(spoken_text) => {
                    // Compaction may have moved the previous text: it is read again.
                    let former = self
                        .field_mut(slot_index, data_field)
                        .map_or(TextContent::ABSENT, |t| *t);
                    self.arena.release_resource(former);
                    self.assign(slot_index, data_field, spoken_text);
                    return Ok(());
                }
                Err(ErrorMirror::ArenaFull) => {
                    if self.arena.garbage() > 0 {
                        self.compact()?;
                        continue;
                    }
                    if attempts_of_eviction >= 64 || !self.evict_a(kept, shared_value) {
                        return Err(ErrorMirror::WithoutSpace);
                    }
                    attempts_of_eviction += 1;
                }
                Err(error) => return Err(error),
            }
        }
    }

    fn assign(&mut self, slot_index: u32, data_field: Field, spoken_text: TextContent) {
        if let Some(destination) = self.field_mut(slot_index, data_field) {
            *destination = spoken_text;
        }
    }
}
