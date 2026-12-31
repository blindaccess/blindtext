//! Writer of the tests that fails when its buffer is full.

use std::fmt::{self, Write};

/// Writes into a borrowed buffer, and fails instead of growing.
pub(crate) struct WriterLimited<'a> {
    pub(crate) buffer: &'a mut [u8],
    pub(crate) written_items: usize,
}

impl Write for WriterLimited<'_> {
    fn write_str(&mut self, spoken_text: &str) -> fmt::Result {
        let Some(end_point) = self.written_items.checked_add(spoken_text.len()) else {
            return Err(fmt::Error);
        };
        if end_point > self.buffer.len() {
            return Err(fmt::Error);
        }
        self.buffer[self.written_items..end_point].copy_from_slice(spoken_text.as_bytes());
        self.written_items = end_point;
        Ok(())
    }
}
