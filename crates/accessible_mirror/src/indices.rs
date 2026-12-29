//! Fixed-capacity hash tables, with no reservations on insert or removal.
//!
//! Linear probing with backward-shift deletion: it leaves no tombstones. The capacity is a power of
//! two and the load never goes above half.

use super::error::ErrorMirror;

/// 64-bit FNV-1a hash over bytes.
#[must_use]
pub(crate) fn hash_bytes(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Mixes a 32-bit integer.
#[must_use]
pub(crate) const fn hash_u32(input_value: u32) -> u64 {
    (input_value as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
}

/// Position of a hash in a table with mask `mask`.
#[allow(clippy::cast_possible_truncation)] // the hash is already masked with the size of the table
fn place(hash: u64, mask: usize) -> usize {
    (hash & mask as u64) as usize
}

fn cells_for(entries: usize) -> Result<usize, ErrorMirror> {
    entries
        .checked_mul(2)
        .and_then(usize::checked_next_power_of_two)
        .map(|cells| cells.max(4))
        .ok_or(ErrorMirror::WithoutMemory)
}

fn book<T: Clone>(cells: usize, input_value: T) -> Result<Box<[T]>, ErrorMirror> {
    let mut vector = Vec::new();
    vector
        .try_reserve_exact(cells)
        .map_err(|_| ErrorMirror::WithoutMemory)?;
    vector.resize(cells, input_value);
    Ok(vector.into_boxed_slice())
}

/// Slot index by hash: each cell stores `slot_index + 1`, zero is empty.
#[derive(Debug)]
pub(crate) struct IndexSlots {
    cells: Box<[u32]>,
    consumed: usize,
}

impl IndexSlots {
    /// Index for up to `entries` slots.
    ///
    /// # Errors
    /// Out of memory.
    pub(crate) fn new(entries: usize) -> Result<Self, ErrorMirror> {
        Ok(Self {
            cells: book(cells_for(entries)?, 0_u32)?,
            consumed: 0,
        })
    }

    fn mask(&self) -> usize {
        self.cells.len().saturating_sub(1)
    }

    /// Finds the slot whose hash is `hash` and for which `equal` returns true.
    pub(crate) fn look_up(&self, hash: u64, equal: impl Fn(u32) -> bool) -> Option<u32> {
        let mask = self.mask();
        let mut item_position = place(hash, mask);
        for _ in 0..self.cells.len() {
            let grid_cell = *self.cells.get(item_position)?;
            if grid_cell == 0 {
                return None;
            }
            let slot_index = grid_cell - 1;
            if equal(slot_index) {
                return Some(slot_index);
            }
            item_position = (item_position + 1) & mask;
        }
        None
    }

    /// Adds a slot that was not there. Returns `false` if the index is full.
    pub(crate) fn insert_item(&mut self, hash: u64, slot_index: u32) -> bool {
        // Above half load a removal may find no empty cell to stop at.
        if self.consumed >= self.cells.len() / 2 {
            return false;
        }
        let mask = self.mask();
        let mut item_position = place(hash, mask);
        for _ in 0..self.cells.len() {
            match self.cells.get_mut(item_position) {
                Some(grid_cell) if *grid_cell == 0 => {
                    *grid_cell = slot_index + 1;
                    self.consumed += 1;
                    return true;
                }
                Some(_) => item_position = (item_position + 1) & mask,
                None => return false,
            }
        }
        false
    }

    /// Removes a slot. `hash_of` gives the hash of any slot still in the index.
    pub(crate) fn remove_from(
        &mut self,
        hash: u64,
        slot_index: u32,
        hash_of: impl Fn(u32) -> u64,
    ) -> bool {
        let mask = self.mask();
        let mut item_position = place(hash, mask);
        let mut found_item = false;
        for _ in 0..self.cells.len() {
            match self.cells.get(item_position) {
                Some(0) | None => return false,
                Some(grid_cell) if *grid_cell == slot_index + 1 => {
                    found_item = true;
                    break;
                }
                Some(_) => item_position = (item_position + 1) & mask,
            }
        }
        if !found_item {
            return false;
        }
        // Backward shift: the gap is filled with the next cell that can occupy it.
        let mut gap = item_position;
        let mut following = (gap + 1) & mask;
        loop {
            let grid_cell = self.cells.get(following).copied().unwrap_or(0);
            if grid_cell == 0 {
                break;
            }
            let ideal = place(hash_of(grid_cell - 1), mask);
            // The cell can fill the gap if its ideal position is not between the gap and it.
            let ideal_distance = following.wrapping_sub(ideal) & mask;
            let gap_distance = following.wrapping_sub(gap) & mask;
            if ideal_distance >= gap_distance {
                if let Some(destination) = self.cells.get_mut(gap) {
                    *destination = grid_cell;
                }
                gap = following;
            }
            following = (following + 1) & mask;
        }
        if let Some(destination) = self.cells.get_mut(gap) {
            *destination = 0;
        }
        self.consumed -= 1;
        true
    }
}

/// A cell of the global index: object identifier and where it points.
#[derive(Clone, Copy, Debug, Default)]
struct CellGlobal {
    id: u32,
    destination: u32,
}

/// From object identifier to its place (application and slot), for the whole mirror.
#[derive(Debug)]
pub(crate) struct IndexGlobal {
    cells: Box<[CellGlobal]>,
    consumed: usize,
}

impl IndexGlobal {
    /// Index for up to `entries` objects.
    ///
    /// # Errors
    /// Out of memory.
    pub(crate) fn new(entries: usize) -> Result<Self, ErrorMirror> {
        Ok(Self {
            cells: book(cells_for(entries)?, CellGlobal::default())?,
            consumed: 0,
        })
    }

    fn mask(&self) -> usize {
        self.cells.len().saturating_sub(1)
    }

    /// How many objects fit without going over half load.
    #[must_use]
    pub(crate) fn buffer_capacity(&self) -> usize {
        self.cells.len() / 2
    }

    /// registered objects.
    #[must_use]
    pub(crate) const fn len(&self) -> usize {
        self.consumed
    }

    /// The place of an object.
    #[must_use]
    pub(crate) fn look_up(&self, id: u32) -> Option<u32> {
        let mask = self.mask();
        let mut item_position = place(hash_u32(id), mask);
        for _ in 0..self.cells.len() {
            let grid_cell = self.cells.get(item_position)?;
            if grid_cell.id == 0 {
                return None;
            }
            if grid_cell.id == id {
                return Some(grid_cell.destination);
            }
            item_position = (item_position + 1) & mask;
        }
        None
    }

    /// Registers a new object. Returns `false` if there is no room.
    pub(crate) fn insert_item(&mut self, id: u32, destination: u32) -> bool {
        if id == 0 || self.consumed >= self.buffer_capacity() {
            return false;
        }
        let mask = self.mask();
        let mut item_position = place(hash_u32(id), mask);
        for _ in 0..self.cells.len() {
            match self.cells.get_mut(item_position) {
                Some(grid_cell) if grid_cell.id == 0 => {
                    *grid_cell = CellGlobal { id, destination };
                    self.consumed += 1;
                    return true;
                }
                Some(_) => item_position = (item_position + 1) & mask,
                None => return false,
            }
        }
        false
    }

    // The cell of an object. The search ends at the first empty one.
    fn position_of(&self, id: u32) -> Option<usize> {
        let mask = self.mask();
        let first = place(hash_u32(id), mask);
        (0..self.cells.len())
            .map(|step| (first + step) & mask)
            .take_while(|position| self.cells.get(*position).is_some_and(|cell| cell.id != 0))
            .find(|position| self.cells.get(*position).is_some_and(|cell| cell.id == id))
    }

    /// removes an object.
    pub(crate) fn remove_from(&mut self, id: u32) -> bool {
        let Some(mut gap) = self.position_of(id) else {
            return false;
        };
        let mask = self.mask();
        let mut following = (gap + 1) & mask;
        loop {
            let grid_cell = self.cells.get(following).copied().unwrap_or_default();
            if grid_cell.id == 0 {
                break;
            }
            let ideal = place(hash_u32(grid_cell.id), mask);
            let ideal_distance = following.wrapping_sub(ideal) & mask;
            let gap_distance = following.wrapping_sub(gap) & mask;
            if ideal_distance >= gap_distance {
                if let Some(destination) = self.cells.get_mut(gap) {
                    *destination = grid_cell;
                }
                gap = following;
            }
            following = (following + 1) & mask;
        }
        if let Some(destination) = self.cells.get_mut(gap) {
            *destination = CellGlobal::default();
        }
        self.consumed -= 1;
        true
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    // Take away one of several objects with the same home cell, and find the rest.
    #[test]
    fn a_removal_keeps_the_objects_behind_a_collision() {
        let ids = [1_u32, 129, 257];
        for removed in ids {
            let mut item_index = IndexGlobal::new(64).unwrap();
            let mask = item_index.mask();
            for id in ids {
                assert_eq!(place(hash_u32(id), mask), place(hash_u32(1), mask));
                assert!(item_index.insert_item(id, id * 10));
            }
            assert!(item_index.remove_from(removed));
            for id in ids {
                let expected = (id != removed).then_some(id * 10);
                assert_eq!(item_index.look_up(id), expected, "{removed} {id}");
            }
        }
    }

    #[test]
    fn global_index_inserts_finds_and_removes_entries() {
        let mut item_index = IndexGlobal::new(64).unwrap();
        for id in 1..=64_u32 {
            assert!(item_index.insert_item(id, id * 10));
        }
        assert!(!item_index.insert_item(65, 0), "pasaría de media carga");
        for id in 1..=64_u32 {
            assert_eq!(item_index.look_up(id), Some(id * 10));
        }
        // Removes the even ones and the odd ones are still found.
        for id in (2..=64_u32).step_by(2) {
            assert!(item_index.remove_from(id));
        }
        for id in 1..=64_u32 {
            let anticipated = (id % 2 == 1).then_some(id * 10);
            assert_eq!(item_index.look_up(id), anticipated, "id {id}");
        }
        assert_eq!(item_index.len(), 32);
        assert!(!item_index.remove_from(2));
    }

    #[test]
    fn slot_index_survives_deletions_in_any_order() {
        let hashes: Vec<u64> = (0..40_u64).map(|n| (n % 5) * 3).collect();
        let mut item_index = IndexSlots::new(40).unwrap();
        for (slot_index, hash) in hashes.iter().enumerate() {
            assert!(item_index.insert_item(*hash, u32::try_from(slot_index).unwrap()));
        }
        for slot_index in (0..40_u32).rev().step_by(3) {
            let hash = hashes[slot_index as usize];
            assert!(
                item_index.remove_from(hash, slot_index, |another_item| hashes
                    [another_item as usize])
            );
        }
        for (slot_index, hash) in hashes.iter().enumerate() {
            let slot_index = u32::try_from(slot_index).unwrap();
            let dismissed = (39 - slot_index) % 3 == 0;
            let matched_item =
                item_index.look_up(*hash, |candidate_option| candidate_option == slot_index);
            assert_eq!(matched_item.is_some(), !dismissed, "ranura {slot_index}");
        }
    }

    // A full table refuses at half load, so that a removal always ends.
    #[test]
    fn a_slot_index_refuses_above_half_load() {
        let mut item_index = IndexSlots::new(2).unwrap();
        assert!(item_index.insert_item(0, 0) && item_index.insert_item(0, 1));
        assert!(!item_index.insert_item(0, 2) && !item_index.insert_item(0, 3));
        assert!(item_index.remove_from(0, 0, |_| 0));
        assert_eq!(item_index.look_up(0, |slot| slot == 1), Some(1));
    }

    #[test]
    fn zero_id_is_not_inserted() {
        let mut item_index = IndexGlobal::new(4).unwrap();
        assert!(!item_index.insert_item(0, 1));
        assert_eq!(item_index.len(), 0);
    }
}
