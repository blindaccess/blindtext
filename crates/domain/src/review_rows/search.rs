//! Searches without depending on provider calls or altering focus.

use super::{ReviewCursor, ReviewRows};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ReviewSearch {
    FromCurrent,
    Next,
    Previous,
}

impl ReviewCursor {
    /// Looks for a match and keeps the previous position if there are no results.
    pub fn find(&mut self, rows: &ReviewRows, query: &str, movement: ReviewSearch) -> bool {
        let lowered: String = query.trim().chars().flat_map(char::to_lowercase).collect();
        if lowered.is_empty() {
            return false;
        }
        let scan = |(index, row): (usize, &super::ReviewRow)| {
            let bound = (index == self.row).then_some(self.offset);
            match_in_row(&row.text, &lowered, movement, bound).map(|byte| (index, byte))
        };
        let all = rows.0.iter().enumerate();
        let result = match movement {
            ReviewSearch::FromCurrent | ReviewSearch::Next => all.skip(self.row).find_map(scan),
            ReviewSearch::Previous => all.take(self.row + 1).rev().find_map(scan),
        };
        let Some((row, offset)) = result else {
            return false;
        };
        self.row = row;
        self.offset = offset;
        true
    }
}

// Keeps the original byte even if case folding changes the length.
fn match_in_row(
    text: &str,
    query: &str,
    movement: ReviewSearch,
    current_offset: Option<usize>,
) -> Option<usize> {
    let mut lowered = String::with_capacity(text.len());
    let mut offsets = Vec::new();
    for (offset, character) in text.char_indices() {
        offsets.push((lowered.len(), offset));
        lowered.extend(character.to_lowercase());
    }
    let mut applicable = offsets.into_iter().filter_map(|(folded, original)| {
        accepted(original, current_offset, movement).then(|| {
            lowered
                .get(folded..)?
                .starts_with(query)
                .then_some(original)
        })?
    });
    match movement {
        ReviewSearch::Previous => applicable.next_back(),
        ReviewSearch::FromCurrent | ReviewSearch::Next => applicable.next(),
    }
}

// The first search includes the current position. Repeating it excludes it.
fn accepted(offset: usize, cursor: Option<usize>, movement: ReviewSearch) -> bool {
    cursor.is_none_or(|current| match movement {
        ReviewSearch::FromCurrent => offset >= current,
        ReviewSearch::Next => offset > current,
        ReviewSearch::Previous => offset < current,
    })
}

#[cfg(test)]
mod tests {
    use super::super::tests::{fragment, point};
    use super::{ReviewCursor, ReviewRows, ReviewSearch};
    use crate::ReviewUnit;

    // The search keeps the original bytes and goes through the empty lines.
    #[test]
    fn searches_forward_and_backward_without_moving_past_the_last_match() {
        let rows = ReviewRows::from_fragments([fragment(
            "Café verde café\n\nOtro CAFÉ final",
            None,
            point(1, 0),
        )]);
        let mut cursor = ReviewCursor::default();
        assert!(cursor.find(&rows, "café", ReviewSearch::FromCurrent));
        assert_eq!(cursor.read(&rows, ReviewUnit::Word), Some("Café"));
        assert!(cursor.find(&rows, "café", ReviewSearch::Next));
        assert_eq!(cursor.read(&rows, ReviewUnit::Word), Some("café"));
        assert!(cursor.find(&rows, "café", ReviewSearch::Next));
        assert_eq!(
            cursor.read(&rows, ReviewUnit::Line),
            Some("Otro CAFÉ final")
        );
        assert!(!cursor.find(&rows, "café", ReviewSearch::Next));
        assert!(cursor.find(&rows, "café", ReviewSearch::Previous));
        assert_eq!(cursor.read(&rows, ReviewUnit::Word), Some("café"));
        assert!(!cursor.find(&rows, "", ReviewSearch::Previous));
    }
}
