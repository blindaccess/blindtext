//! Text arena of an application: a single capped buffer, without a `String` per object.
//!
//! The texts are stored one after another. Changing a text leaves garbage that is recovered when
//! compacting. Growing the arena is the only reservation allowed when applying an event to the
//! mirror.

use super::error::ErrorMirror;

/// Maximum bytes of a stored text. A longer name is cut at a character boundary: long content is
/// read through the `Text` interface, not through the name.
pub const MAXIMUM_TEXT: usize = 4096;
/// Bytes of the path of an object. A longer one is not kept, because its beginning names another.
pub const MAXIMUM_PATH: usize = 256;

/// Position of a text within its application's arena.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TextContent {
    displacement: u32,
    length: u32,
}

impl TextContent {
    /// The value is not known. A known, empty text is different.
    pub(crate) const ABSENT: Self = Self {
        displacement: u32::MAX,
        length: 0,
    };

    /// `true` if the value is not known.
    #[must_use]
    pub(crate) const fn is_absent(self) -> bool {
        self.displacement == u32::MAX
    }

    /// Bytes it occupies.
    #[must_use]
    pub(crate) const fn length(self) -> usize {
        self.length as usize
    }
}

/// Cuts `spoken_text` to `greatest` bytes without splitting a character.
#[must_use]
pub(crate) fn crop(spoken_text: &str, greatest: usize) -> &str {
    if spoken_text.len() <= greatest {
        return spoken_text;
    }
    let mut cutoff = greatest;
    while cutoff > 0 && !spoken_text.is_char_boundary(cutoff) {
        cutoff -= 1;
    }
    spoken_text.get(..cutoff).unwrap_or_default()
}

/// The text buffer.
#[derive(Debug)]
pub(crate) struct Arena {
    bytes: Vec<u8>,
    garbage: usize,
    limit: usize,
}

impl Arena {
    /// Empty arena with `starting` bytes reserved and a size cap of `limit`.
    ///
    /// # Errors
    /// No memory for the initial reservation.
    pub(crate) fn new(starting: usize, limit: usize) -> Result<Self, ErrorMirror> {
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(starting.min(limit))
            .map_err(|_| ErrorMirror::WithoutMemory)?;
        Ok(Self {
            bytes,
            garbage: 0,
            limit,
        })
    }

    /// Bytes in use by live texts.
    #[must_use]
    pub(crate) fn living(&self) -> usize {
        self.bytes.len().saturating_sub(self.garbage)
    }

    /// occupied bytes, live or garbage.
    #[must_use]
    pub(crate) fn in_use(&self) -> usize {
        self.bytes.len()
    }

    /// Garbage bytes that compaction would recover.
    #[must_use]
    pub(crate) const fn garbage(&self) -> usize {
        self.garbage
    }

    /// Limit of the arena in bytes.
    #[must_use]
    pub(crate) const fn limit(&self) -> usize {
        self.limit
    }

    /// The bytes of a text, or `None` if it is absent or the position is not valid.
    #[must_use]
    pub(crate) fn bytes(&self, spoken_text: TextContent) -> Option<&[u8]> {
        if spoken_text.is_absent() {
            return None;
        }
        let startup_state = spoken_text.displacement as usize;
        self.bytes
            .get(startup_state..startup_state.checked_add(spoken_text.length())?)
    }

    /// The text as `&str`. The arena only stores valid text, but it is validated anyway.
    #[must_use]
    pub(crate) fn spoken_text(&self, spoken_text: TextContent) -> Option<&str> {
        std::str::from_utf8(self.bytes(spoken_text)?).ok()
    }

    /// Appends bytes at the end.
    ///
    /// # Errors
    /// [`ErrorMirror::ArenaFull`] if it would pass the limit, [`ErrorMirror::WithoutMemory`] if
    /// there is no memory.
    pub(crate) fn add_to_end(&mut self, project_data: &[u8]) -> Result<TextContent, ErrorMirror> {
        let new_long = self
            .bytes
            .len()
            .checked_add(project_data.len())
            .ok_or(ErrorMirror::ArenaFull)?;
        if new_long > self.limit || u32::try_from(new_long).is_err() {
            return Err(ErrorMirror::ArenaFull);
        }
        let displacement = u32::try_from(self.bytes.len()).map_err(|_| ErrorMirror::ArenaFull)?;
        let length = u32::try_from(project_data.len()).map_err(|_| ErrorMirror::ArenaFull)?;
        // Grow in blocks, to avoid reserving for each text.
        if new_long > self.bytes.capacity() {
            let additional = project_data.len().max(self.bytes.capacity() / 2).max(4096);
            let additional = additional.min(self.limit.saturating_sub(self.bytes.len()));
            self.bytes
                .try_reserve(additional.max(project_data.len()))
                .map_err(|_| ErrorMirror::WithoutMemory)?;
        }
        self.bytes.extend_from_slice(project_data);
        Ok(TextContent {
            displacement,
            length,
        })
    }

    /// Rewrites a text in place if the new one fits in the space of the previous one. The excess
    /// becomes garbage. Returns `None` if it does not fit.
    pub(crate) fn rewrite(
        &mut self,
        previous: TextContent,
        project_data: &[u8],
    ) -> Option<TextContent> {
        if previous.is_absent() || project_data.len() > previous.length() {
            return None;
        }
        let startup_state = previous.displacement as usize;
        let destination = self
            .bytes
            .get_mut(startup_state..startup_state.checked_add(project_data.len())?)?;
        destination.copy_from_slice(project_data);
        let length = u32::try_from(project_data.len()).ok()?;
        self.garbage = self
            .garbage
            .saturating_add(previous.length() - project_data.len());
        Some(TextContent {
            displacement: previous.displacement,
            length,
        })
    }

    /// Counts a text as garbage. It is not read again.
    pub(crate) fn release_resource(&mut self, spoken_text: TextContent) {
        if !spoken_text.is_absent() {
            self.garbage = self.garbage.saturating_add(spoken_text.length());
        }
    }

    /// A new arena with only the live content of this one, ready to copy the texts that are still
    /// in use.
    ///
    /// # Errors
    /// Out of memory.
    pub(crate) fn empties_for_compact(&self) -> Result<Self, ErrorMirror> {
        Self::new(self.living().saturating_add(4096), self.limit)
    }

    /// Copies a text from `origin_state` into this arena.
    ///
    /// # Errors
    /// No room or no memory.
    pub(crate) fn copy_of(
        &mut self,
        origin_state: &Self,
        spoken_text: TextContent,
    ) -> Result<TextContent, ErrorMirror> {
        match origin_state.bytes(spoken_text) {
            Some(project_data) => self.add_to_end(project_data),
            None => Ok(TextContent::ABSENT),
        }
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    #[test]
    fn stores_and_reads_text_and_distinguishes_empty_from_missing() {
        let mut arena = Arena::new(16, 1024).unwrap();
        let hello = arena.add_to_end("hola".as_bytes()).unwrap();
        let blank = arena.add_to_end(b"").unwrap();
        assert_eq!(arena.spoken_text(hello), Some("hola"));
        assert_eq!(arena.spoken_text(blank), Some(""));
        assert_eq!(arena.spoken_text(TextContent::ABSENT), None);
        assert!(!blank.is_absent());
    }

    #[test]
    fn respects_limit() {
        let mut arena = Arena::new(0, 8).unwrap();
        arena.add_to_end(b"12345678").unwrap();
        assert_eq!(arena.add_to_end(b"9"), Err(ErrorMirror::ArenaFull));
    }

    #[test]
    fn in_place_rewrite_leaves_garbage_without_growth() {
        let mut arena = Arena::new(0, 64).unwrap();
        let spoken_text = arena.add_to_end(b"abcdef").unwrap();
        let new_item = arena.rewrite(spoken_text, b"xyz").unwrap();
        assert_eq!(arena.spoken_text(new_item), Some("xyz"));
        assert_eq!((arena.in_use(), arena.garbage()), (6, 3));
        assert!(arena.rewrite(new_item, b"mas largo").is_none());
    }

    #[test]
    fn invalid_position_does_not_panic() {
        let mut arena = Arena::new(0, 64).unwrap();
        let spoken_text = arena.add_to_end(b"abc").unwrap();
        let another_item = Arena::new(0, 64).unwrap();
        assert_eq!(another_item.bytes(spoken_text), None);
    }

    #[test]
    fn trimming_does_not_split_characters() {
        assert_eq!(crop("canción", 6), "canci");
        assert_eq!(crop("canción", 7), "canció");
        assert_eq!(crop("abc", 5), "abc");
        assert_eq!(crop("ñ", 1), "");
    }
}
