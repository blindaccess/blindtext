//! Fixed widths for the devices that compile the decoder again for each new width.

#[cfg(test)]
mod test_suite;

use std::num::NonZeroUsize;

use super::{CHANNELS, ErrorRatePiper, SegmentPiper};

/// The widest window whose samples of every channel fit in memory.
const WIDEST: usize = isize::MAX as usize / size_of::<f32>() / CHANNELS;

/// Frames of the first window of a phrase and of the other ones, with the margin of each border.
///
/// The first one is narrower, so the phrase starts sooner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowsPiper {
    first: usize,
    following: usize,
    margin: usize,
}

impl WindowsPiper {
    /// Checks that every window has room for something more than its margins.
    ///
    /// # Errors
    /// A window is all margin or too wide, or the first one is the widest.
    pub const fn new_item(
        first: usize,
        following: usize,
        margin: usize,
    ) -> Result<Self, ErrorRatePiper> {
        if first <= margin
            || following < first
            || following > WIDEST
            || following - margin <= margin
        {
            return Err(ErrorRatePiper::LimitsInvalid);
        }
        Ok(Self {
            first,
            following,
            margin,
        })
    }

    /// Both widths, from the narrowest.
    #[must_use]
    pub const fn widths(self) -> [usize; 2] {
        [self.first, self.following]
    }

    pub(super) const fn margin(self) -> usize {
        self.margin
    }

    /// The longest segment that a window holds from this frame. The end needs no margin.
    pub(super) fn segment(self, start: usize, total: usize) -> Option<SegmentPiper> {
        let missing = NonZeroUsize::new(total.checked_sub(start)?)?;
        let width = if start == 0 {
            self.first
        } else {
            self.following
        };
        let room = width - start.min(self.margin);
        let pictures = if missing.get() <= room {
            missing
        } else {
            NonZeroUsize::new(room - self.margin)?
        };
        Some(SegmentPiper {
            startup_state: start,
            pictures,
        })
    }
}
