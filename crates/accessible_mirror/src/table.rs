//! Object table of an application: fixed-size slots, an index by path, and an arena of texts.
//!
//! Everything is reserved when the application is registered. When there is no free slot or the
//! arena reaches its limit, the least used is evicted using the clock algorithm: each query sets a
//! bit, and the clock clears bits as it passes and evicts the first slot that was already cleared.

use super::arena::{Arena, MAXIMUM_PATH, TextContent};
use super::departures::Departures;
use super::error::ErrorMirror;
use super::indices::{IndexGlobal, IndexSlots, hash_bytes};
use super::late_changes::private_until;
use super::option_flags;

mod slot_index;
mod texts;
pub(crate) use slot_index::Slot;

/// Bit of `ATSPI_STATE_DEFUNCT` (6) in the state set; in the domain it is `State::Obsolete`.
pub(crate) const BIT_DEFUNCT: u64 = 1 << 6;

/// Index value or count that is not yet known.
pub(crate) const UNKNOWN: i32 = -1;

/// Which text of a slot is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Field {
    DirectoryPath,
    Name,
    Description,
    Attributes,
    Relations,
}

/// What all tables share: the identifier counter, the global index and who went away.
#[derive(Debug)]
pub(crate) struct Shared {
    pub(crate) next_id: u32,
    pub(crate) global: IndexGlobal,
    pub(crate) departures: Departures,
}

/// Counters of a table.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct StatisticsTable {
    pub(crate) evictions: u64,
    pub(crate) compactions: u64,
}

/// The objects of an application.
#[derive(Debug)]
pub(crate) struct TableApplication {
    bus: Box<str>,
    slots: Box<[Slot]>,
    available: Box<[u32]>,
    amount_free: usize,
    per_path: IndexSlots,
    arena: Arena,
    clock: usize,
    /// Changes in the order of any children, to know which indexes came before.
    pub(super) order_clock: u32,
    base_global: u32,
    summary_statistics: StatisticsTable,
}

fn hash_of_slot(slots: &[Slot], arena: &Arena, slot_index: u32) -> u64 {
    let path = slots.get(slot_index as usize).map(|r| r.path);
    hash_bytes(path.and_then(|t| arena.bytes(t)).unwrap_or_default())
}

impl TableApplication {
    /// Table for `buffer_capacity` objects and an arena of up to `limit_arena` bytes.
    ///
    /// # Errors
    /// Zero capacity, or out of memory.
    pub(crate) fn new(
        bus: &str,
        buffer_capacity: usize,
        limit_arena: usize,
        base_global: u32,
    ) -> Result<Self, ErrorMirror> {
        let capacity_u32 =
            u32::try_from(buffer_capacity).map_err(|_| ErrorMirror::LimitsInvalid)?;
        if buffer_capacity == 0 {
            return Err(ErrorMirror::LimitsInvalid);
        }
        let mut slots = Vec::new();
        slots
            .try_reserve_exact(buffer_capacity)
            .map_err(|_| ErrorMirror::WithoutMemory)?;
        slots.resize_with(buffer_capacity, Slot::empties);
        let mut available = Vec::new();
        available
            .try_reserve_exact(buffer_capacity)
            .map_err(|_| ErrorMirror::WithoutMemory)?;
        // Low-numbered ones come out first.
        available.extend((0..capacity_u32).rev());
        Ok(Self {
            bus: bus.into(),
            slots: slots.into_boxed_slice(),
            available: available.into_boxed_slice(),
            amount_free: buffer_capacity,
            per_path: IndexSlots::new(buffer_capacity)?,
            arena: Arena::new(64 * 1024, limit_arena)?,
            clock: 0,
            order_clock: 0,
            base_global,
            summary_statistics: StatisticsTable::default(),
        })
    }

    /// Bus name of the application.
    #[must_use]
    pub(crate) fn bus(&self) -> &str {
        &self.bus
    }

    /// Capacity in objects.
    #[must_use]
    pub(crate) fn buffer_capacity(&self) -> usize {
        self.slots.len()
    }

    /// Stored objects, including placeholders.
    #[must_use]
    pub(crate) fn occupied_items(&self) -> usize {
        self.slots.len().saturating_sub(self.amount_free)
    }

    /// The text arena.
    #[must_use]
    pub(crate) const fn arena(&self) -> &Arena {
        &self.arena
    }

    /// Eviction and compaction counters.
    #[must_use]
    pub(crate) const fn summary_statistics(&self) -> StatisticsTable {
        self.summary_statistics
    }

    /// Global position of a slot, for the global index.
    #[must_use]
    pub(crate) fn destination_global(&self, slot_index: u32) -> u32 {
        self.base_global.saturating_add(slot_index)
    }

    /// The slot at the given position, if occupied.
    #[must_use]
    pub(crate) fn slot_index(&self, slot_index: u32) -> Option<&Slot> {
        self.slots.get(slot_index as usize).filter(|r| r.occupied())
    }

    /// The slot to modify, if occupied.
    pub(crate) fn slot_mut(&mut self, slot_index: u32) -> Option<&mut Slot> {
        self.slots
            .get_mut(slot_index as usize)
            .filter(|r| r.occupied())
    }

    /// All slots with their position, occupied or not.
    pub(crate) fn slots(&self) -> impl Iterator<Item = (u32, &Slot)> {
        (0_u32..).zip(self.slots.iter())
    }

    /// The text of a field of a slot.
    #[must_use]
    pub(crate) fn text(&self, slot_index: u32, field: Field) -> Option<&str> {
        let r = self.slot_index(slot_index)?;
        let text = match field {
            Field::DirectoryPath => r.path,
            Field::Name => r.object_name,
            Field::Description => r.details,
            Field::Attributes => r.attributes,
            Field::Relations => r.relations,
        };
        self.arena.text(text)
    }

    /// The bytes of a field of a slot.
    #[must_use]
    pub(crate) fn bytes(&self, slot_index: u32, field: Field) -> Option<&[u8]> {
        let r = self.slot_index(slot_index)?;
        let text = match field {
            Field::DirectoryPath => r.path,
            Field::Name => r.object_name,
            Field::Description => r.details,
            Field::Attributes => r.attributes,
            Field::Relations => r.relations,
        };
        self.arena.bytes(text)
    }

    /// Looks up an object by its path.
    #[must_use]
    pub(crate) fn look_up(&self, path: &str) -> Option<u32> {
        let slots = &self.slots;
        let arena = &self.arena;
        let bytes = path.as_bytes();
        self.per_path
            .look_up(hash_bytes(bytes), |candidate_option| {
                slots
                    .get(candidate_option as usize)
                    .and_then(|r| arena.bytes(r.path))
                    .is_some_and(|stored_state| stored_state == bytes)
            })
    }

    /// Marks the slot as recently used.
    pub(crate) fn tap(&self, slot_index: u32) {
        if let Some(r) = self.slots.get(slot_index as usize) {
            r.usage_text.set(true);
        }
    }

    /// The object at that path, created as a placeholder if it was not there. Returns the slot and
    /// whether it is new.
    ///
    /// Does not reserve memory: uses a free slot or evicts. A `protected` one is not evicted.
    ///
    /// # Errors
    /// Identifiers exhausted, path too long, or no space.
    pub(crate) fn get_or_create(
        &mut self,
        path: &str,
        protected: Option<u32>,
        shared_value: &mut Shared,
    ) -> Result<(u32, bool), ErrorMirror> {
        if let Some(slot_index) = self.look_up(path) {
            self.tap(slot_index);
            return Ok((slot_index, false));
        }
        if path.len() > MAXIMUM_PATH {
            return Err(ErrorMirror::PathTooLong);
        }
        if shared_value.next_id == u32::MAX {
            return Err(ErrorMirror::IdentifiersExhausted);
        }
        let slot_index = self
            .make_room(protected, shared_value)
            .ok_or(ErrorMirror::WithoutSpace)?;
        let id = shared_value.next_id;
        let Some(destination) = self.slots.get_mut(slot_index as usize) else {
            return Err(ErrorMirror::WithoutSpace);
        };
        *destination = Slot::marker(id);
        // A slot without a path cannot be evicted while it is written.
        let place = (slot_index, Field::DirectoryPath);
        if let Err(error) = self.store(place, path.as_bytes(), protected, shared_value) {
            self.return_free(slot_index);
            return Err(error);
        }
        let hash = hash_bytes(path.as_bytes());
        if !self.per_path.insert_item(hash, slot_index)
            || !shared_value
                .global
                .insert_item(id, self.destination_global(slot_index))
        {
            self.per_path.remove_from(hash, slot_index, |another_item| {
                hash_of_slot(&self.slots, &self.arena, another_item)
            });
            shared_value.global.remove_from(id);
            self.release_texts(slot_index);
            self.return_free(slot_index);
            return Err(ErrorMirror::WithoutSpace);
        }
        shared_value.next_id = id.saturating_add(1);
        Ok((slot_index, true))
    }

    // A free slot, after evicting others if there is none.
    fn make_room(&mut self, protected: Option<u32>, shared_value: &mut Shared) -> Option<u32> {
        loop {
            if let Some(free) = self.remove_free() {
                return Some(free);
            }
            if !self.evict_a([protected, None], shared_value) {
                return None;
            }
        }
    }

    fn remove_free(&mut self) -> Option<u32> {
        let new_item = self.amount_free.checked_sub(1)?;
        let slot_index = self.available.get(new_item).copied()?;
        self.amount_free = new_item;
        Some(slot_index)
    }

    fn return_free(&mut self, slot_index: u32) {
        if let Some(r) = self.slots.get_mut(slot_index as usize) {
            *r = Slot::empties();
        }
        if let Some(grid_cell) = self.available.get_mut(self.amount_free) {
            *grid_cell = slot_index;
            self.amount_free += 1;
        }
    }

    fn release_texts(&mut self, slot_index: u32) {
        let Self { slots, arena, .. } = self;
        if let Some(r) = slots.get_mut(slot_index as usize) {
            for text in r.texts() {
                arena.release_resource(*text);
                *text = TextContent::ABSENT;
            }
        }
    }

    /// Removes an object from the table and the indexes. Returns its identifier.
    pub(crate) fn remove_from(
        &mut self,
        slot_index: u32,
        shared_value: &mut Shared,
    ) -> Option<u32> {
        let id = self.slot_index(slot_index)?.id;
        self.note_departure(slot_index, shared_value);
        let hash = hash_of_slot(&self.slots, &self.arena, slot_index);
        let Self {
            per_path,
            slots,
            arena,
            ..
        } = self;
        per_path.remove_from(hash, slot_index, |another_item| {
            hash_of_slot(slots, arena, another_item)
        });
        shared_value.global.remove_from(id);
        self.release_texts(slot_index);
        self.return_free(slot_index);
        Some(id)
    }

    // Remember an object that may be private, because what it said may not have been spoken yet.
    fn note_departure(&self, slot_index: u32, shared_value: &mut Shared) {
        if let Some(slot) = self.slot_index(slot_index)
            && let Some(until) = private_until(slot, &shared_value.departures)
            && let Some(path) = self.arena.bytes(slot.path)
        {
            shared_value.departures.note(&self.bus, path, until);
        }
    }

    /// Removes all objects from the global index: the application is going away.
    pub(crate) fn remove_of_global(&self, shared_value: &mut Shared) {
        for (position, slot) in (0_u32..).zip(&self.slots).filter(|(_, r)| r.occupied()) {
            self.note_departure(position, shared_value);
            shared_value.global.remove_from(slot.id);
        }
    }

    /// Evicts the least used slot, without touching the root or the protected ones.
    fn evict_a(&mut self, protected: [Option<u32>; 2], shared_value: &mut Shared) -> bool {
        let total = self.slots.len();
        for _ in 0..total.saturating_mul(2) {
            let hand = self.clock;
            self.clock = (self.clock + 1) % total.max(1);
            let Some(r) = self.slots.get(hand) else {
                continue;
            };
            let Ok(item_position) = u32::try_from(hand) else {
                continue;
            };
            let is_protected = protected.contains(&Some(item_position));
            if !r.occupied() || r.has(option_flags::ROOT) || is_protected {
                continue;
            }
            if r.usage_text.replace(false) {
                continue;
            }
            self.remove_from(item_position, shared_value);
            self.summary_statistics.evictions = self.summary_statistics.evictions.saturating_add(1);
            return true;
        }
        false
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    fn shared_value(entries: usize) -> Shared {
        Shared {
            next_id: 1,
            global: IndexGlobal::new(entries).unwrap(),
            departures: Departures::default(),
        }
    }

    #[test]
    fn creates_searches_and_removes_by_path() {
        let mut comp = shared_value(16);
        let mut table = TableApplication::new(":1.1", 8, 4096, 0).unwrap();
        let (a, new_instance) = table.get_or_create("/a", None, &mut comp).unwrap();
        assert!(new_instance);
        let (another_item, new_instance) = table.get_or_create("/a", None, &mut comp).unwrap();
        assert!(!new_instance);
        assert_eq!(a, another_item);
        assert_eq!(table.look_up("/a"), Some(a));
        assert_eq!(table.text(a, Field::DirectoryPath), Some("/a"));
        let id = table.slot_index(a).unwrap().id;
        assert_eq!(comp.global.look_up(id), Some(table.destination_global(a)));
        assert_eq!(table.remove_from(a, &mut comp), Some(id));
        assert_eq!(table.look_up("/a"), None);
        assert_eq!(comp.global.look_up(id), None);
        assert_eq!(table.occupied_items(), 0);
    }

    #[test]
    fn identifiers_are_not_recycled_but_slots_are() {
        let mut comp = shared_value(16);
        let mut table = TableApplication::new(":1.1", 2, 4096, 0).unwrap();
        let (a, _) = table.get_or_create("/a", None, &mut comp).unwrap();
        let id_a = table.slot_index(a).unwrap().id;
        table.remove_from(a, &mut comp);
        let (b, _) = table.get_or_create("/b", None, &mut comp).unwrap();
        assert_eq!(a, b, "la ranura se reutiliza");
        assert_ne!(table.slot_index(b).unwrap().id, id_a, "el identificador no");
    }

    #[test]
    fn no_free_slots_evict_least_used_and_preserve_root() {
        let mut comp = shared_value(16);
        let mut table = TableApplication::new(":1.1", 3, 4096, 0).unwrap();
        let (root, _) = table.get_or_create("/raiz", None, &mut comp).unwrap();
        table.slot_mut(root).unwrap().option_flags |= option_flags::ROOT;
        table.get_or_create("/vieja", None, &mut comp).unwrap();
        table.get_or_create("/nueva", None, &mut comp).unwrap();
        // The usage bits of all of them are cleared except the most recent one.
        for (_, r) in table.slots() {
            r.usage_text.set(false);
        }
        let (new_instance, _) = table.get_or_create("/nueva", None, &mut comp).unwrap();
        table.get_or_create("/otra", None, &mut comp).unwrap();
        assert!(table.look_up("/raiz").is_some(), "la raíz no se expulsa");
        assert!(table.look_up("/vieja").is_none(), "la menos usada se fue");
        assert_eq!(table.look_up("/nueva"), Some(new_instance));
        assert_eq!(table.summary_statistics().evictions, 1);
    }

    // The first one that the clock finds was just asked about, so it has another chance, only one.
    #[test]
    fn what_was_used_has_a_second_chance() {
        let mut comp = shared_value(16);
        let mut table = TableApplication::new(":1.1", 3, 4096, 0).unwrap();
        let (root, _) = table.get_or_create("/root", None, &mut comp).unwrap();
        table.slot_mut(root).unwrap().option_flags |= option_flags::ROOT;
        for path in ["/old", "/new"] {
            table.get_or_create(path, None, &mut comp).unwrap();
        }
        for (_, slot) in table.slots() {
            slot.usage_text.set(false);
        }
        let (old, _) = table.get_or_create("/old", None, &mut comp).unwrap();
        table.get_or_create("/other", None, &mut comp).unwrap();
        assert!(table.look_up("/new").is_none() && table.look_up("/old") == Some(old));
        assert!(!table.slot_index(old).unwrap().usage_text.get());
        // the one that came last was used later than the one that had its chance
        table.get_or_create("/last", None, &mut comp).unwrap();
        assert!(table.look_up("/old").is_none() && table.look_up("/other").is_some());
    }

    // A new object whose path does not fit leaves the one that asked for it in place.
    #[test]
    fn a_new_path_does_not_evict_the_protected_object() {
        let mut comp = shared_value(16);
        let mut table = TableApplication::new(":1.1", 2, 4, 0).unwrap();
        let (child, _) = table.get_or_create("/a", None, &mut comp).unwrap();
        let id = table.slot_index(child).unwrap().id;
        assert_eq!(
            table.get_or_create("/bb", Some(child), &mut comp),
            Err(ErrorMirror::WithoutSpace)
        );
        assert_eq!(table.look_up("/a"), Some(child));
        assert_eq!(table.slot_index(child).unwrap().id, id);
        // without protection the older one leaves its place
        assert!(table.get_or_create("/bb", None, &mut comp).is_ok());
        assert_eq!(table.look_up("/a"), None);
    }

    #[test]
    fn arena_compacts_at_limit_then_evicts() {
        let mut comp = shared_value(64);
        let mut table = TableApplication::new(":1.1", 8, 64, 0).unwrap();
        let (a, _) = table.get_or_create("/a", None, &mut comp).unwrap();
        let (b, _) = table.get_or_create("/b", None, &mut comp).unwrap();
        table
            .place_text(a, Field::Name, &[b'x'; 24], &mut comp)
            .unwrap();
        table
            .place_text(b, Field::Name, &[b'y'; 24], &mut comp)
            .unwrap();
        // The name of `a` shrinks in place and then grows: the arena reaches the limit and
        // compacts.
        table
            .place_text(a, Field::Name, &[b'w'; 10], &mut comp)
            .unwrap();
        table
            .place_text(a, Field::Name, &[b'z'; 20], &mut comp)
            .unwrap();
        assert_eq!(table.text(a, Field::Name).map(str::len), Some(20));
        assert_eq!(table.text(b, Field::Name).map(str::len), Some(24));
        assert!(table.summary_statistics().compactions >= 1);
        // With no garbage to recover, to store another large text `b` must be evicted.
        table.tap(a);
        for (_, r) in table.slots() {
            if r.id != table.slot_index(a).unwrap().id {
                r.usage_text.set(false);
            }
        }
        table
            .place_text(a, Field::Description, &[b'd'; 20], &mut comp)
            .unwrap();
        assert!(table.look_up("/b").is_none());
        assert_eq!(table.text(a, Field::Name).map(str::len), Some(20));
        assert!(table.arena().in_use() <= 64);
    }

    // Many small objects go away for a long name, and the arena is copied once.
    #[test]
    fn a_long_text_takes_the_place_of_many_small_ones_at_once() {
        let mut comp = shared_value(512);
        let mut table = TableApplication::new(":1.1", 256, 4096, 0).unwrap();
        let (a, _) = table.get_or_create("/a", None, &mut comp).unwrap();
        let mut count = 0;
        while table.arena().in_use() + 16 <= 4096 {
            let path = format!("/{count:015}");
            table.get_or_create(&path, None, &mut comp).unwrap();
            count += 1;
        }
        assert!(count > 200);
        let name = [b'x'; 3000];
        table.place_text(a, Field::Name, &name, &mut comp).unwrap();
        assert_eq!(table.text(a, Field::Name).map(str::len), Some(3000));
        let statistics = table.summary_statistics();
        assert_eq!(statistics.compactions, 1);
        assert!(statistics.evictions > 64);
        // the name that is replaced leaves its place to the new one
        table
            .place_text(a, Field::Name, &[b'y'; 4094], &mut comp)
            .unwrap();
        assert_eq!(table.text(a, Field::Name).map(str::len), Some(4094));
        assert_eq!(table.summary_statistics().compactions, 2);
    }

    // A text that does not fit takes nobody away.
    #[test]
    fn a_text_that_never_fits_evicts_nothing() {
        let mut comp = shared_value(16);
        let mut table = TableApplication::new(":1.1", 4, 16, 0).unwrap();
        let (a, _) = table.get_or_create("/a", None, &mut comp).unwrap();
        table.get_or_create("/b", None, &mut comp).unwrap();
        let refused = table.place_text(a, Field::Name, &[b'x'; 15], &mut comp);
        assert_eq!(refused, Err(ErrorMirror::WithoutSpace));
        assert!(table.look_up("/b").is_some());
    }

    #[test]
    fn text_that_cannot_fit_even_after_eviction_returns_error() {
        let mut comp = shared_value(16);
        let mut table = TableApplication::new(":1.1", 4, 16, 0).unwrap();
        let (a, _) = table.get_or_create("/a", None, &mut comp).unwrap();
        assert_eq!(
            table.place_text(a, Field::Name, &[b'x'; 100], &mut comp),
            Err(ErrorMirror::WithoutSpace)
        );
        assert_eq!(table.text(a, Field::DirectoryPath), Some("/a"));
    }
}
