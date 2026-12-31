use std::{
    hash::{DefaultHasher, Hash, Hasher},
    ops::Range,
};

use crate::{NavigationDirection, ObjectId, ReviewPoint};

use super::{ReviewRow, ReviewRows};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewUnit {
    Line,
    Word,
    Character,
}

// Identifies a line and its byte offset without retaining its text.
#[derive(Clone, Copy)]
pub struct ReviewBookmark {
    row: usize,
    offset: usize,
    fingerprint: u64,
    /// The lines before and after it, which tell equal ones apart.
    around: [Option<u64>; 2],
}

impl ReviewBookmark {
    // Count the neighbors that a line has in common with the one that was saved.
    fn neighbors_kept(&self, rows: &ReviewRows, row: usize) -> usize {
        let around = fingerprints_around(rows, row);
        let pairs = self.around.iter().zip(around);
        pairs.filter(|(before, now)| **before == *now).count()
    }
}

#[derive(Clone, Default)]
pub struct ReviewCursor {
    pub(super) row: usize,
    pub(super) offset: usize,
}

impl ReviewCursor {
    // Check for available lines without moving the review cursor.
    #[must_use]
    pub fn near_end(&self, rows: &ReviewRows, distance: usize) -> bool {
        rows.get(self.row).is_some() && rows.get(self.row.saturating_add(distance)).is_none()
    }

    // Check for lines above without moving the review cursor.
    #[must_use]
    pub fn near_start(&self, rows: &ReviewRows, distance: usize) -> bool {
        rows.get(self.row).is_some() && self.row < distance
    }

    // Capture the line before its provider objects can disappear.
    #[must_use]
    pub fn bookmark(&self, rows: &ReviewRows) -> Option<ReviewBookmark> {
        Some(ReviewBookmark {
            row: self.row,
            offset: self.offset,
            fingerprint: line_fingerprint(rows.get(self.row)?),
            around: fingerprints_around(rows, self.row),
        })
    }

    // Restore a matching line after the provider rebuilt its objects. Among equal lines it is the one
    // that keeps its neighbors, and without them nobody knows which one it was.
    pub fn locate_bookmark(&mut self, rows: &ReviewRows, bookmark: ReviewBookmark) -> bool {
        let matches = |text: &str| {
            text.is_char_boundary(bookmark.offset) && line_fingerprint(text) == bookmark.fingerprint
        };
        let equal_lines = rows.0.iter().enumerate();
        let candidates: Vec<_> = equal_lines
            .filter(|(_, row)| matches(&row.text))
            .map(|(index, _)| (bookmark.neighbors_kept(rows, index), index))
            .collect();
        let Some(&(most, _)) = candidates.iter().max() else {
            return false;
        };
        let mut best = candidates.iter().filter(|(kept, _)| *kept == most);
        let row = match (candidates.len(), best.clone().count()) {
            (1, _) | (_, 1) => best.next().map(|&(_, index)| index),
            _ => best
                .find(|&&(kept, index)| kept > 0 && index == bookmark.row)
                .map(|&(_, index)| index),
        };
        let Some(row) = row else {
            return false;
        };
        self.row = row;
        self.offset = bookmark.offset;
        true
    }

    /// Keeps the line if it still exists when the view is renewed.
    pub fn refresh(&mut self, rows: &ReviewRows) {
        self.row = self.row.min(rows.0.len().saturating_sub(1));
        self.offset = 0;
    }

    /// Gets the object and the position under the review cursor.
    #[must_use]
    pub fn source_position(&self, rows: &ReviewRows) -> Option<ReviewPoint> {
        let row = rows.0.get(self.row)?;
        let span = row.source.iter().find(|span| {
            span.bytes.contains(&self.offset)
                || (self.offset == row.text.len() && span.bytes.end == self.offset)
        })?;
        let before = row.text.get(span.bytes.start..self.offset)?;
        let distance = span.measure.places(before);
        Some(ReviewPoint {
            object: span.point.object,
            offset: span.point.offset.checked_add(distance)?,
        })
    }

    /// Move to a visible character, or to the end of the line where the caret waits.
    pub fn locate_source(&mut self, rows: &ReviewRows, point: ReviewPoint) -> bool {
        let find = |place: fn(&ReviewRow, ReviewPoint) -> Option<usize>| {
            let mut rows = rows.0.iter().enumerate();
            rows.find_map(|(index, row)| Some((index, place(row, point)?)))
        };
        let Some((row, position)) = find(provider_byte).or_else(|| find(end_byte)) else {
            return false;
        };
        self.row = row;
        let segments = &rows.0[row].characters;
        let index = segments.partition_point(|span| span.end <= position);
        self.offset = segments.get(index).map_or(position, |span| span.start);
        true
    }

    // Places the point on the first visible run of the source object.
    pub fn locate_object(&mut self, rows: &ReviewRows, object: ObjectId) -> bool {
        let Some((row, span)) = rows.0.iter().enumerate().find_map(|(index, row)| {
            let span = row.source.iter().find(|span| span.point.object == object)?;
            Some((index, span))
        }) else {
            return false;
        };
        self.row = row;
        self.offset = span.bytes.start;
        true
    }

    /// Reads the unit at the current height and position.
    #[must_use]
    pub fn read<'a>(&self, rows: &'a ReviewRows, unit: ReviewUnit) -> Option<&'a str> {
        let row = rows.0.get(self.row)?;
        match unit {
            ReviewUnit::Line => Some(&row.text),
            _ => Some(self.unit_at(row, unit).unwrap_or("")),
        }
    }

    /// Advances one unit and keeps the position when reaching a boundary.
    pub fn step(
        &mut self,
        rows: &ReviewRows,
        unit: ReviewUnit,
        direction: NavigationDirection,
    ) -> bool {
        if matches!(unit, ReviewUnit::Line) {
            return self.step_line(rows, direction);
        }
        let Some((row, offset)) = self.adjacent_text(rows, unit, direction) else {
            return false;
        };
        self.row = row;
        self.offset = offset;
        true
    }

    // Looks up the run under the cursor, including the composed grapheme.
    fn unit_at<'a>(&self, row: &'a ReviewRow, unit: ReviewUnit) -> Option<&'a str> {
        let segments = text_spans(row, unit);
        let index = segments.partition_point(|span| span.end <= self.offset);
        row.text.get(segments.get(index)?.clone())
    }

    // When changing lines, places the cursor at the start.
    fn step_line(&mut self, rows: &ReviewRows, direction: NavigationDirection) -> bool {
        let next = match direction {
            NavigationDirection::Previous => self.row.checked_sub(1),
            NavigationDirection::Next => self.row.checked_add(1),
        };
        let Some(next) = next.filter(|index| *index < rows.0.len()) else {
            return false;
        };
        self.row = next;
        self.offset = 0;
        true
    }

    // Walks through the bands until it finds a unit in the requested direction.
    fn adjacent_text(
        &self,
        rows: &ReviewRows,
        unit: ReviewUnit,
        direction: NavigationDirection,
    ) -> Option<(usize, usize)> {
        let find = |(index, row): (usize, &ReviewRow)| {
            let spans = text_spans(row, unit);
            let offset = (self.row == index).then_some(self.offset);
            neighbor(spans, offset, direction).map(|span| (index, span.start))
        };
        let enumerate = rows.0.iter().enumerate();
        match direction {
            NavigationDirection::Previous => enumerate.take(self.row + 1).rev().find_map(find),
            NavigationDirection::Next => enumerate.skip(self.row).find_map(find),
        }
    }
}

impl ReviewRows {
    /// Moves the cursor from a space to the unit after it, which is the one that is read, so that
    /// the next one is not the same.
    pub fn rest(&self, cursor: &mut ReviewCursor, unit: ReviewUnit) {
        let Some(row) = self.0.get(cursor.row) else {
            return;
        };
        let spans = text_spans(row, unit);
        let index = spans.partition_point(|span| span.end <= cursor.offset);
        if let Some(span) = spans.get(index) {
            cursor.offset = cursor.offset.max(span.start);
        }
    }
}

// Fingerprint the lines before and after this one.
fn fingerprints_around(rows: &ReviewRows, row: usize) -> [Option<u64>; 2] {
    [row.checked_sub(1), row.checked_add(1)].map(|index| {
        index
            .and_then(|index| rows.get(index))
            .map(line_fingerprint)
    })
}

// Fingerprint a line without retaining its contents.
fn line_fingerprint(text: &str) -> u64 {
    let mut fingerprint = DefaultHasher::new();
    text.hash(&mut fingerprint);
    fingerprint.finish()
}

// Keeps a cursor that falls on an empty line of the provider.
fn provider_byte(row: &ReviewRow, point: ReviewPoint) -> Option<usize> {
    row.source
        .iter()
        .filter(|span| span.point.object == point.object)
        .find_map(|span| {
            let distance = point.offset.checked_sub(span.point.offset)?;
            let text = row.text.get(span.bytes.clone())?;
            if text.is_empty() && distance == 0 {
                return Some(span.bytes.start);
            }
            Some(span.bytes.start + span.measure.byte_at(text, distance)?)
        })
}

// Accept the place after the last character that an object has in a line.
fn end_byte(row: &ReviewRow, point: ReviewPoint) -> Option<usize> {
    row.source
        .iter()
        .filter(|span| span.point.object == point.object)
        .find_map(|span| {
            let text = row.text.get(span.bytes.clone())?;
            let end = span.point.offset.checked_add(span.measure.places(text))?;
            if end != point.offset {
                return None;
            }
            if span.bytes.end == row.text.len() {
                return Some(span.bytes.end);
            }
            // The text of another object follows, so stay on the last character.
            let (byte, _) = text.char_indices().next_back()?;
            Some(span.bytes.start + byte)
        })
}

// Selects the index matching the unit being walked.
fn text_spans(row: &ReviewRow, unit: ReviewUnit) -> &[Range<usize>] {
    match unit {
        ReviewUnit::Word => &row.words,
        ReviewUnit::Character => &row.characters,
        ReviewUnit::Line => &[],
    }
}

// Excludes the current position in the cursor's band.
fn neighbor(
    spans: &[Range<usize>],
    offset: Option<usize>,
    direction: NavigationDirection,
) -> Option<&Range<usize>> {
    match (direction, offset) {
        (NavigationDirection::Previous, Some(offset)) => {
            spans.iter().rev().find(|span| span.end <= offset)
        }
        (NavigationDirection::Next, Some(offset)) => spans.iter().find(|span| span.start > offset),
        (NavigationDirection::Previous, None) => spans.last(),
        (NavigationDirection::Next, None) => spans.first(),
    }
}

#[cfg(test)]
mod tests {
    use crate::NavigationDirection::{Next, Previous};

    use super::super::tests::{fragment, point};
    use super::{ReviewCursor, ReviewRows, ReviewUnit};

    // From the space between two words the current one and the next one are not the same.
    #[test]
    fn a_word_is_not_read_twice_from_a_space() {
        let rows = ReviewRows::from_fragments([fragment("  one two three", None, point(1, 0))]);
        let mut cursor = ReviewCursor::default();
        for expected in ["one", "two", "three"] {
            rows.rest(&mut cursor, ReviewUnit::Word);
            assert_eq!(cursor.read(&rows, ReviewUnit::Word), Some(expected));
            assert_eq!(
                cursor.step(&rows, ReviewUnit::Word, Next),
                expected != "three"
            );
        }
    }

    // An equal line that takes the place of the saved one is told apart by its neighbors.
    #[test]
    fn a_repeated_line_is_found_by_its_neighbors() {
        let page = |lines: &str| ReviewRows::from_fragments([fragment(lines, None, point(1, 0))]);
        let mut cursor = ReviewCursor::default();
        let before = page("A\nMás\nB");
        assert!(cursor.step(&before, ReviewUnit::Line, Next));
        let bookmark = cursor.bookmark(&before).unwrap();
        for (lines, expected) in [
            ("A\nMás\nB", Some(1)),
            ("X\nMás\nA\nMás\nB", Some(3)),
            ("X\nMás\nY\nMás\nZ", None),
            ("X\nMás\nY", Some(1)),
        ] {
            let now = page(lines);
            let mut cursor = ReviewCursor::default();
            let found = cursor.locate_bookmark(&now, bookmark);
            assert_eq!(found.then_some(cursor.row), expected, "{lines}");
        }
    }

    // The word crosses empty lines. The line keeps them.
    #[test]
    fn advances_by_lines_and_words() {
        let rows = ReviewRows::from_fragments([fragment(
            "primera línea\n\núltima fila",
            None,
            point(1, 0),
        )]);
        let mut cursor = ReviewCursor::default();
        assert!(!cursor.near_end(&rows, 2));
        assert!(cursor.near_start(&rows, 1));
        assert!(!cursor.step(&rows, ReviewUnit::Word, Previous));
        assert!(cursor.step(&rows, ReviewUnit::Line, Next));
        assert!(cursor.near_end(&rows, 2));
        assert!(!cursor.near_start(&rows, 1));
        assert_eq!(cursor.read(&rows, ReviewUnit::Line), Some(""));
        assert!(cursor.step(&rows, ReviewUnit::Word, Next));
        assert_eq!(cursor.read(&rows, ReviewUnit::Word), Some("última"));
        assert!(cursor.step(&rows, ReviewUnit::Word, Previous));
        assert_eq!(cursor.read(&rows, ReviewUnit::Word), Some("línea"));
    }

    // A missing object is reported and leaves the cursor where it was.
    #[test]
    fn missing_object_keeps_the_cursor() {
        let rows = ReviewRows::from_fragments([
            fragment("uno", Some((0, 10)), point(1, 0)),
            fragment("dos", Some((0, 30)), point(2, 0)),
        ]);
        let mut cursor = ReviewCursor::default();
        assert!(cursor.locate_object(&rows, point(2, 0).object));
        assert!(!cursor.locate_object(&rows, point(3, 0).object));
        assert_eq!(cursor.read(&rows, ReviewUnit::Line), Some("dos"));
    }

    // Breaks and trimmed fragments keep provider positions.
    #[test]
    fn translates_review_and_provider_positions() {
        let rows = ReviewRows::from_fragments([
            fragment("café\n\ncol", None, point(1, 8)),
            fragment("uno", Some((0, 10)), point(2, 25)),
            fragment("dos", Some((25, 10)), point(3, 25)),
        ]);
        let mut cursor = ReviewCursor::default();

        assert!(cursor.locate_source(&rows, point(1, 11)));
        assert_eq!(cursor.read(&rows, ReviewUnit::Character), Some("é"));
        assert_eq!(cursor.source_position(&rows), Some(point(1, 11)));
        assert!(cursor.locate_source(&rows, point(1, 13)));
        assert_eq!(cursor.read(&rows, ReviewUnit::Line), Some(""));
        assert_eq!(cursor.source_position(&rows), Some(point(1, 13)));
        assert!(cursor.locate_source(&rows, point(1, 14)));
        assert_eq!(cursor.read(&rows, ReviewUnit::Line), Some("col"));
        assert!(cursor.locate_source(&rows, point(3, 25)));
        assert_eq!(cursor.read(&rows, ReviewUnit::Word), Some("dos"));
        assert!(!cursor.locate_source(&rows, point(1, 25)));
        assert_eq!(cursor.source_position(&rows), Some(point(3, 25)));
        assert!(cursor.step(&rows, ReviewUnit::Word, Previous));
        assert_eq!(cursor.source_position(&rows), Some(point(2, 25)));
    }

    // A caret that waits after the last character stays on its own line.
    #[test]
    fn caret_at_the_end_of_a_line_is_located() {
        let rows = ReviewRows::from_fragments([
            fragment("hola\nchau", None, point(1, 0)),
            fragment("ver", Some((0, 30)), point(2, 0)),
            fragment("más", Some((25, 30)), point(3, 0)),
        ]);
        let mut cursor = ReviewCursor::default();
        for (place, line) in [(4, "hola"), (5, "chau"), (9, "chau")] {
            assert!(cursor.locate_source(&rows, point(1, place)));
            assert_eq!(cursor.read(&rows, ReviewUnit::Line), Some(line));
            assert_eq!(cursor.source_position(&rows), Some(point(1, place)));
        }
        assert!(cursor.step(&rows, ReviewUnit::Character, Previous));
        assert_eq!(cursor.read(&rows, ReviewUnit::Character), Some("u"));
        assert!(!cursor.locate_source(&rows, point(1, 10)));

        assert!(cursor.locate_source(&rows, point(2, 3)));
        assert_eq!(cursor.read(&rows, ReviewUnit::Character), Some("r"));
    }

    // A grapheme with a combining accent takes up one position.
    #[test]
    fn moves_by_grapheme_at_character_boundaries() {
        let rows = ReviewRows::from_fragments([fragment("me\u{301} \nñ", None, point(1, 0))]);
        let mut cursor = ReviewCursor::default();
        assert!(cursor.step(&rows, ReviewUnit::Character, Next));
        assert_eq!(cursor.read(&rows, ReviewUnit::Character), Some("e\u{301}"));
        assert!(cursor.step(&rows, ReviewUnit::Character, Next));
        assert_eq!(cursor.read(&rows, ReviewUnit::Character), Some(" "));
        assert!(cursor.step(&rows, ReviewUnit::Character, Next));
        assert_eq!(cursor.read(&rows, ReviewUnit::Character), Some("ñ"));
        assert!(!cursor.step(&rows, ReviewUnit::Character, Next));
    }
}
