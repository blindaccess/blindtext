//! What a selection covers in each object of a document, to tell how it changed.

use crate::RangeText;

/// Stretches of one selection that can be followed.
const MAXIMUM_PARTS: usize = 128;

/// A stretch of the text of one object. Each object is known by a number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Part {
    object: u64,
    start: usize,
    end: usize,
    /// Its characters. An application may count some of them as two places.
    characters: usize,
}

/// The stretches of a selection that goes through several objects.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectedParts {
    parts: [Part; MAXIMUM_PARTS],
    count: usize,
    complete: bool,
}

impl SelectedParts {
    /// No selection.
    #[must_use]
    pub const fn new_item() -> Self {
        let empty = Part {
            object: 0,
            start: 0,
            end: 0,
            characters: 0,
        };
        Self {
            parts: [empty; MAXIMUM_PARTS],
            count: 0,
            complete: true,
        }
    }

    /// Forgets every stretch.
    pub const fn clear(&mut self) {
        self.count = 0;
        self.complete = true;
    }

    /// Notes that the selection has more than its stretches.
    pub const fn give_up(&mut self) {
        self.complete = false;
    }

    /// Whether the stretches are the whole selection.
    #[must_use]
    pub const fn is_complete(&self) -> bool {
        self.complete
    }

    /// Adds a stretch of so many characters, which may continue another one of the same object.
    pub fn add(&mut self, object: u64, range: RangeText, characters: usize) {
        if range.is_empty_value() {
            return;
        }
        let (start, end) = (range.startup_state(), range.end_point());
        let continued = self.parts[..self.count]
            .iter_mut()
            .find(|part| part.object == object && part.end == start);
        if let Some(part) = continued {
            part.end = end;
            part.characters += characters;
        } else if let Some(free) = self.parts.get_mut(self.count) {
            *free = Part {
                object,
                start,
                end,
                characters,
            };
            self.count += 1;
        } else {
            self.complete = false;
        }
    }

    /// Whether a character of an object is selected.
    #[must_use]
    pub fn has(&self, object: u64, offset: usize) -> bool {
        self.parts[..self.count]
            .iter()
            .any(|part| part.object == object && (part.start..part.end).contains(&offset))
    }

    /// Characters of all the stretches.
    #[must_use]
    pub fn total(&self) -> usize {
        self.parts[..self.count]
            .iter()
            .map(|part| part.characters)
            .sum()
    }
}

impl Default for SelectedParts {
    fn default() -> Self {
        Self::new_item()
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    fn range(start: usize, end: usize) -> RangeText {
        RangeText::new_item(start, end, end).unwrap()
    }

    // The stretches of one object are joined, and those of another one are apart.
    #[test]
    fn joins_the_stretches_that_continue() {
        let mut parts = SelectedParts::new_item();
        parts.add(1, range(0, 1), 1);
        parts.add(7, range(3, 5), 1);
        parts.add(1, range(1, 2), 1);
        parts.add(9, range(4, 4), 0);
        assert_eq!((parts.count, parts.total()), (2, 3));
        assert!(parts.has(1, 1) && parts.has(7, 4));
        assert!(!parts.has(1, 2) && !parts.has(7, 2) && !parts.has(9, 4));
        parts.clear();
        assert!(!parts.has(1, 0) && parts.is_complete());
    }

    // A selection with too many objects is not taken as whole.
    #[test]
    fn notes_when_it_does_not_fit() {
        let mut parts = SelectedParts::new_item();
        for object in 0..MAXIMUM_PARTS as u64 {
            parts.add(object, range(0, 1), 1);
        }
        assert!(parts.is_complete());
        parts.add(u64::MAX, range(0, 1), 1);
        assert!(!parts.is_complete());
        assert_eq!(parts.total(), MAXIMUM_PARTS);
    }
}
