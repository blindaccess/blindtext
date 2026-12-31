//! Writing of the containers: arrays, structures, dictionary entries and variants.

use super::Writer;
use crate::alignment::Alignment;
use crate::faults::ErrorCable;
use crate::screen_reader::LONG_MAXIMUM_LIST;
use crate::signature::{DEPTH_MAXIMUM_TOTAL, TypeUnique};

/// Open array. It is handed to [`Writer::close_list`], which fills in its length.
#[derive(Debug)]
#[must_use]
pub struct MarkList {
    position_long: usize,
    start_elements: usize,
}

impl Writer<'_> {
    /// Opens an array of elements of the requested type: writes the provisional length and the
    /// padding of the element, which is written even if the array ends up empty.
    ///
    /// # Errors
    /// [`ErrorCable::DepthTotalExceeded`] o [`ErrorCable::BufferInsufficient`].
    pub fn open_list(&mut self, element: TypeUnique<'_>) -> Result<MarkList, ErrorCable> {
        self.raise_depth()?;
        self.write_number(0_u32)?;
        // The length has just been written: it is always 4 bytes before.
        let position_long = self.item_position.saturating_sub(size_of::<u32>());
        self.line_up(element.alignment())?;
        Ok(MarkList {
            position_long,
            start_elements: self.item_position,
        })
    }

    /// Closes an array and fills in its length, which does not count the initial padding.
    ///
    /// # Errors
    /// [`ErrorCable::ListTooMuchLong`] if the limit is exceeded.
    pub fn close_list(
        &mut self,
        MarkList {
            position_long,
            start_elements,
        }: MarkList,
    ) -> Result<(), ErrorCable> {
        let length = self.item_position.saturating_sub(start_elements);
        if length > LONG_MAXIMUM_LIST {
            return Err(ErrorCable::ListTooMuchLong { length });
        }
        self.patch_long(position_long, length)?;
        self.lower_depth();
        Ok(())
    }

    /// Opens a struct or a dictionary entry, which are written the same way.
    ///
    /// # Errors
    /// [`ErrorCable::DepthTotalExceeded`] o [`ErrorCable::BufferInsufficient`].
    pub fn open_structure(&mut self) -> Result<(), ErrorCable> {
        self.raise_depth()?;
        self.line_up(Alignment::Eight)
    }

    /// Closes a struct or a dictionary entry.
    pub fn close_structure(&mut self) {
        self.lower_depth();
    }

    /// Opens a variant of the requested type: writes its signature. The value follows.
    ///
    /// # Errors
    /// [`ErrorCable::DepthTotalExceeded`] o [`ErrorCable::BufferInsufficient`].
    pub fn open_variant(&mut self, value_type: TypeUnique<'_>) -> Result<(), ErrorCable> {
        self.raise_depth()?;
        self.write_signature_raw(value_type.bytes())
    }

    /// Closes a variant.
    pub fn close_variant(&mut self) {
        self.lower_depth();
    }

    fn raise_depth(&mut self) -> Result<(), ErrorCable> {
        if self.depth >= DEPTH_MAXIMUM_TOTAL {
            return Err(ErrorCable::DepthTotalExceeded);
        }
        self.depth = self.depth.saturating_add(1);
        Ok(())
    }

    fn lower_depth(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }
}
