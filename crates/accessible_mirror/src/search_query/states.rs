//! The states of an answer, which an event or another answer may have made old.

use domain::StateSet;

use super::EditorObject;
use crate::option_flags;
use crate::table::BIT_DEFUNCT;

impl EditorObject<'_> {
    /// Writes the states of an answer and gives those that hold, because an event may be newer.
    pub fn states(&mut self, mut states: StateSet) -> StateSet {
        // another answer came after the events that were lost, and this one is from before them
        if self.is_late(option_flags::OBSOLETE_STATES) {
            let slot = self.table.slot_index(self.slot_index);
            return slot.map_or(states, |slot| StateSet::from_bits(slot.states));
        }
        let mut put = 0;
        if let Some(r) = self.table.slot_mut(self.slot_index) {
            r.states = r.late.merge_states(self.asked, states.bits(), r.states);
            states = StateSet::from_bits(r.states);
            if r.states & BIT_DEFUNCT != 0 {
                put = option_flags::DEFUNCT;
            }
        }
        self.option_flags(option_flags::OBSOLETE_STATES | option_flags::DEFUNCT, put);
        states
    }
}
