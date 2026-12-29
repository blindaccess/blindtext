//! Complete UTF-8 write into storage provided by the consumer.
use std::fmt::{self, Write};

pub(crate) struct BoundedText<'a> {
    pub(crate) space: &'a mut [u8],
    pub(crate) used: usize,
}

impl<'a> BoundedText<'a> {
    pub(crate) fn new(space: &'a mut [u8]) -> Self {
        Self { space, used: 0 }
    }
}

impl Write for BoundedText<'_> {
    fn write_str(&mut self, spoken_text: &str) -> fmt::Result {
        let destination = self
            .space
            .get_mut(self.used..)
            .and_then(|free| free.get_mut(..spoken_text.len()))
            .ok_or(fmt::Error)?;
        destination.copy_from_slice(spoken_text.as_bytes());
        self.used += spoken_text.len();
        Ok(())
    }
}
