//! Marks as old what the application has to say again, without any event about it.

use domain::{ObjectId, StateSet};

use super::item_set::Mirror;
use super::table::option_flags;

impl Mirror {
    // Mark some data of a known object as old, given by their flags.
    pub(crate) fn invalidate_data(&mut self, object: ObjectId, data: u16) {
        if let Some((application, _, index)) = self.locate(object)
            && let Some((table, _)) = self.table_and_shared(application)
            && let Some(slot) = table.slot_mut(index)
        {
            slot.option_flags |= data;
        }
    }

    /// The record of a transient object is confirmed when it gets focus again.
    pub(crate) fn invalidate_token_transient(&mut self, bus: &str, file_path: &str) {
        let Some((table, _)) = self
            .application_layer(bus)
            .and_then(|id| self.table_and_shared(id))
        else {
            return;
        };
        let Some(slot_index) = table
            .look_up(file_path)
            .and_then(|item_position| table.slot_mut(item_position))
        else {
            return;
        };
        if StateSet::desde_bits(slot_index.states).includes(domain::State::Transient) {
            slot_index.option_flags |= option_flags::OBSOLETE_NAME
                | option_flags::OBSOLETE_DESCRIPTION
                | option_flags::OBSOLETE_PARENT
                | option_flags::OBSOLETE_CHILDREN
                | option_flags::OBSOLETE_ROLE
                | option_flags::OBSOLETE_STATES;
        }
    }
}
