//! How full the table of an application is, to tell it in a diagnosis.

use super::table::TableApplication;

/// The room of an application and what it has used.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ApplicationUsage {
    pub objects: usize,
    pub capacity: usize,
    /// Bytes of the texts that are still of some object, of all that were written and of the limit.
    pub living_text: usize,
    pub written_text: usize,
    pub text_limit: usize,
    /// Objects that left their place to others.
    pub evictions: u64,
    /// Times that the texts were packed again.
    pub compactions: u64,
}

impl TableApplication {
    // Tell how full the table is.
    pub(super) fn usage(&self) -> ApplicationUsage {
        let (arena, statistics) = (self.arena(), self.summary_statistics());
        ApplicationUsage {
            objects: self.occupied_items(),
            capacity: self.buffer_capacity(),
            living_text: arena.living(),
            written_text: arena.in_use(),
            text_limit: arena.limit(),
            evictions: statistics.evictions,
            compactions: statistics.compactions,
        }
    }
}
