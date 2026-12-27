//! Bit sets of the `Collection` rules.
//!
//! Roles and states travel as `ai`: the value `n` sets bit `n`, the first integer holds bits 0 to
//! 31, the second holds bits 32 to 63, and so on. Example from the reference: role 83 is only sent
//! as `{ 0, 0, 0x80000, 0 }`.

use infrastructure_dbus::{ErrorCable, TypeUnique, Writer};

/// Integers used by the state set: 64 bits.
pub const WORDS_STATES: usize = 2;

/// Integers used by the role set, as in the reference example.
pub const WORDS_ROLES: usize = 4;

// Keeps the bit pattern when writing signed integers.
pub(crate) fn write_words(output_writer: &mut Writer<'_>, words: &[u32]) -> Result<(), ErrorCable> {
    let mark = output_writer.open_list(TypeUnique::new_item(b"i")?)?;
    for &integer in words {
        output_writer.write_i32(i32::from_ne_bytes(integer.to_ne_bytes()))?;
    }
    output_writer.close_list(mark)
}
