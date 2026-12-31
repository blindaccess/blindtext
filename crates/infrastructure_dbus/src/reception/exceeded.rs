//! A first message that is larger than the whole buffer: what is known of it, and how it is skipped.

use super::{ErrorReception, Reception, StateReception};
use crate::faults::ErrorCable;
use crate::masthead::HeaderFixed;

impl Reception<'_> {
    /// The complete header (fixed part and fields) of the first message when it is larger than the
    /// buffer, with its total length. `None` if the first message fits or if part of the header is
    /// still missing.
    ///
    /// # Errors
    /// Returns the fixed-header errors.
    pub fn first_exceeded(&self) -> Result<Option<(usize, &[u8])>, ErrorReception> {
        let StateReception::Surpassed { length } = self.current_status()? else {
            return Ok(None);
        };
        let project_data = self
            .buffer_data
            .get(self.startup_state..self.end_point)
            .ok_or(ErrorCable::OutsideOfRange {
                item_position: self.startup_state,
                request: length,
            })?;
        let fixed = HeaderFixed::read_from(project_data)?;
        Ok(project_data
            .get(..fixed.start_body)
            .map(|header_state| (length, header_state)))
    }

    /// Whether the header of the first message is larger than the whole buffer.
    ///
    /// # Errors
    /// Returns the fixed-header errors.
    #[cfg(target_os = "linux")]
    pub(crate) fn has_endless_header(&self) -> Result<bool, ErrorReception> {
        let StateReception::Surpassed { .. } = self.current_status()? else {
            return Ok(false);
        };
        let fixed = HeaderFixed::read_from(self.bytes_pending())?;
        Ok(fixed.start_body > self.buffer_data.len())
    }

    /// Forgets the first message, which is larger than the buffer, and the bytes of it that have
    /// already arrived. The ones still missing are discarded when read, without being stored. Does
    /// not reserve memory.
    ///
    /// # Errors
    /// Returns the fixed-header errors or `MessageIncomplete` if the first message is not an
    /// oversized one.
    pub fn discard_exceeded(&mut self) -> Result<(), ErrorReception> {
        let StateReception::Surpassed { length } = self.current_status()? else {
            return Err(ErrorReception::MessageIncomplete);
        };
        // The oversized frame is the last one the buffer could see: nothing comes after it.
        self.bypass = length.saturating_sub(self.long_accumulated());
        self.startup_state = 0;
        self.end_point = 0;
        self.following = 0;
        self.end_frame = None;
        self.surpassed = None;
        Ok(())
    }
}
