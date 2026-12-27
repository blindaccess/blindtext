//! Data shared by the two cut probes.

/// Protocol shared with the injector: symbol, unichar, release and code slot.
pub const EVENTS_CUTOFF: [(u32, u32, bool, usize); 8] = [
    (97, 97, false, 0),
    (97, 97, true, 0),
    (0xFFE3, 0, false, 1),
    (0xFFE3, 0, true, 1),
    (0xFFE4, 0, false, 2),
    (0xFFE4, 0, true, 2),
    (98, 98, false, 3),
    (98, 98, true, 3),
];
