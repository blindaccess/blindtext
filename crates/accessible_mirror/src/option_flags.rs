//! Flags of the slot and staleness marks of its data.

/// The object reported that it is destroyed.
pub const DEFUNCT: u16 = 1 << 0;
/// Only the path is known: someone named it as a parent and its record has not arrived yet.
pub const MARKER: u16 = 1 << 1;
/// The parent belongs to another bus name, and is not mapped to an identifier.
pub const PARENT_EXTERNAL: u16 = 1 << 2;
/// Root of the application: it is not evicted.
pub const ROOT: u16 = 1 << 3;
pub const OBSOLETE_ROLE: u16 = 1 << 4;
pub const OBSOLETE_STATES: u16 = 1 << 5;
pub const OBSOLETE_NAME: u16 = 1 << 6;
pub const OBSOLETE_DESCRIPTION: u16 = 1 << 7;
pub const OBSOLETE_PARENT: u16 = 1 << 8;
pub const OBSOLETE_CHILDREN: u16 = 1 << 9;
pub const OBSOLETE_INDEX: u16 = 1 << 10;
pub const OBSOLETE_INTERFACES: u16 = 1 << 11;
pub const OBSOLETE_ATTRIBUTES: u16 = 1 << 12;
pub const OBSOLETE_RELATIONS: u16 = 1 << 13;
/// The table metadata changed. It is queried when navigating the table, outside the focus batch.
pub const OBSOLETE_TABLE: u16 = 1 << 14;
/// The position or size of the component changed since the last geometry read.
pub const OBSOLETE_GEOMETRY: u16 = 1 << 15;
/// All stale-data bits.
pub const ALL_OBSOLETE: u16 = OBSOLETE_ROLE
    | OBSOLETE_STATES
    | OBSOLETE_NAME
    | OBSOLETE_DESCRIPTION
    | OBSOLETE_PARENT
    | OBSOLETE_CHILDREN
    | OBSOLETE_INDEX
    | OBSOLETE_INTERFACES
    | OBSOLETE_ATTRIBUTES
    | OBSOLETE_RELATIONS;
