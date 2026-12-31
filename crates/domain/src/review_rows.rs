//! Orders the visible fragments and keeps the lines that can be traversed.

mod cursor;
mod measure;
mod search;

pub use self::cursor::{ReviewBookmark, ReviewCursor, ReviewUnit};
pub use self::measure::RunMeasure;
pub use self::search::ReviewSearch;

use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

use crate::ObjectId;

// Identifies the character within the object that offers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReviewPoint {
    pub object: ObjectId,
    pub offset: usize,
}

// Places the fragment on a line of the window.
#[derive(Clone, Copy)]
pub struct ReviewCoordinates {
    pub x: i32,
    pub y: i32,
}

// Associates the visible content with its origin and position.
pub struct ReviewFragment<'a> {
    pub text: &'a str,
    pub window_position: Option<ReviewCoordinates>,
    pub source: ReviewPoint,
    pub continues_line: bool,
    pub measure: RunMeasure,
}

#[derive(Default)]
pub struct ReviewRows(Vec<ReviewRow>);

struct ReviewRow {
    text: String,
    words: Vec<Range<usize>>,
    characters: Vec<Range<usize>>,
    source: Vec<SourceSpan>,
}

impl ReviewRow {
    // Indexes words and graphemes when taking the view.
    fn new(text: &str, source: Vec<SourceSpan>) -> Self {
        let span = |(start, unit): (usize, &str)| start..start + unit.len();
        Self {
            text: text.to_owned(),
            words: text.unicode_word_indices().map(span).collect(),
            characters: text.grapheme_indices(true).map(span).collect(),
            source,
        }
    }
}

impl ReviewCursor {
    /// The objects that gave the text of the line under the cursor.
    pub fn line_sources(&self, rows: &ReviewRows) -> impl Iterator<Item = ObjectId> {
        let spans = rows.0.get(self.row).map(|row| row.source.iter());
        spans.into_iter().flatten().map(|span| span.point.object)
    }
}

impl ReviewRows {
    /// Orders by height the spans that have geometry, and keeps the order of the others.
    #[must_use]
    pub fn from_fragments<'a>(fragments: impl IntoIterator<Item = ReviewFragment<'a>>) -> Self {
        Self::assemble(fragments, true)
    }

    // Keeps the provider's lines when the document lacks geometry.
    #[must_use]
    pub fn from_document_fragments<'a>(
        fragments: impl IntoIterator<Item = ReviewFragment<'a>>,
    ) -> Self {
        Self::assemble(fragments, false)
    }

    // Groups the bands that share a height and arranges their spans from left to right.
    fn assemble<'a>(
        fragments: impl IntoIterator<Item = ReviewFragment<'a>>,
        join_unpositioned: bool,
    ) -> Self {
        let mut fragments: Vec<_> = fragments.into_iter().collect();
        let mut rows = Vec::new();
        for run in fragments.chunk_by_mut(|left, right| {
            left.window_position.is_some() && right.window_position.is_some()
                || left.window_position.is_none()
                    && right.window_position.is_none()
                    && right.continues_line
        }) {
            run.sort_by_key(|fragment| fragment.window_position.map(|point| (point.y, point.x)));
            for band in run.chunk_by(|left, right| {
                let y = line_y(left);
                y == line_y(right) && (join_unpositioned || y.is_some() || right.continues_line)
            }) {
                append_rows(&mut rows, band);
            }
        }
        Self(rows)
    }

    /// Adds the empty line after the last line break of an object, where its caret waits. The
    /// provider may not give that line, and only a caret in it says that it exists.
    pub fn open_line_at(&mut self, caret: ReviewPoint) {
        let ends_before = |row: &ReviewRow| {
            let span = row.source.last()?;
            let text = row.text.get(span.bytes.clone())?;
            let end = span.point.offset.checked_add(span.measure.places(text))?;
            // a break is one character or two, and what follows a cut text is not one
            (span.point.object == caret.object && !span.measure.is_cut)
                .then(|| caret.offset.checked_sub(end))
                .flatten()
                .filter(|breaks| (1..=2).contains(breaks))
        };
        let is_last = |row: &ReviewRow| {
            let mut spans = row.source.iter();
            spans.any(|span| span.point.object == caret.object)
        };
        if let Some(index) = self.0.iter().rposition(is_last)
            && ends_before(&self.0[index]).is_some()
        {
            let source = vec![SourceSpan {
                bytes: 0..0,
                point: caret,
                measure: RunMeasure::default(),
            }];
            self.0.insert(index + 1, ReviewRow::new("", source));
        }
    }

    /// Recovers a line without repeating the query to the accessible tree.
    #[must_use]
    pub fn get(&self, index: usize) -> Option<&str> {
        self.0.get(index).map(|row| row.text.as_str())
    }
}

// Returns the height that groups the fragments of the line.
fn line_y(fragment: &ReviewFragment<'_>) -> Option<i32> {
    fragment.window_position.map(|point| point.y)
}

// Relates the bytes of a band to the provider's offset.
struct SourceSpan {
    bytes: Range<usize>,
    point: ReviewPoint,
    measure: RunMeasure,
}

impl SourceSpan {
    // Trims the run to one line and re-expresses its bytes from scratch.
    fn within_line(&self, text: &str, line: Range<usize>) -> Option<Self> {
        let start = self.bytes.start.max(line.start);
        let end = self.bytes.end.min(line.end);
        if start > end || (start == end && !line.is_empty()) {
            return None;
        }
        let skipped = self.measure.places(text.get(self.bytes.start..start)?);
        Some(Self {
            bytes: start - line.start..end - line.start,
            point: ReviewPoint {
                object: self.point.object,
                offset: self.point.offset.checked_add(skipped)?,
            },
            measure: self.measure,
        })
    }
}

/// Joins a band and separates the line breaks the application reported.
fn append_rows(rows: &mut Vec<ReviewRow>, band: &[ReviewFragment<'_>]) {
    let (text, spans) = join_band(band);
    let lines = text
        .split_inclusive('\n')
        .chain(text.is_empty().then_some(""));
    let mut offset = 0;
    for line in lines {
        let content = line.lines().next().unwrap_or("");
        let range = offset..offset + content.len();
        let source = spans
            .iter()
            .filter_map(|span| span.within_line(&text, range.clone()))
            .collect();
        rows.push(ReviewRow::new(content, source));
        offset += line.len();
    }
}

// Keeps the original runs and leaves the added separator without offset.
fn join_band(band: &[ReviewFragment<'_>]) -> (String, Vec<SourceSpan>) {
    let mut text = String::new();
    let mut spans = Vec::with_capacity(band.len());
    for fragment in band {
        if !text.is_empty()
            && !fragment.continues_line
            && !fragment.text.is_empty()
            && !text.ends_with(char::is_whitespace)
            && !fragment.text.starts_with(char::is_whitespace)
        {
            text.push(' ');
        }
        let start = text.len();
        text.push_str(fragment.text);
        spans.push(SourceSpan {
            bytes: start..text.len(),
            point: fragment.source,
            measure: fragment.measure,
        });
    }
    (text, spans)
}

#[cfg(test)]
mod tests {
    use super::{
        ObjectId, ReviewCoordinates, ReviewCursor, ReviewFragment, ReviewPoint, ReviewRows,
        ReviewUnit, RunMeasure,
    };

    // Creates a provider position for the review tests.
    pub(super) fn point(object: u32, offset: usize) -> ReviewPoint {
        ReviewPoint {
            object: ObjectId::new(object).unwrap(),
            offset,
        }
    }

    // Creates a borrowed text run with optional coordinates.
    pub(super) fn fragment(
        text: &str,
        position: Option<(i32, i32)>,
        source: ReviewPoint,
    ) -> ReviewFragment<'_> {
        ReviewFragment {
            text,
            window_position: position.map(|(x, y)| ReviewCoordinates { x, y }),
            source,
            continues_line: false,
            measure: RunMeasure::default(),
        }
    }

    // Sorts by band and by horizontal position within each line.
    #[test]
    fn groups_fragments_by_window_height() {
        let rows = ReviewRows::from_fragments([
            fragment("última", Some((0, 32)), point(1, 0)),
            fragment("dos", Some((40, 4)), point(2, 0)),
            fragment("uno", Some((0, 4)), point(3, 0)),
        ]);

        assert_eq!(rows.get(0), Some("uno dos"));
        assert_eq!(rows.get(1), Some("última"));
    }

    // The caret waits after the last break, in a line that the provider did not give.
    #[test]
    fn a_caret_opens_the_last_empty_line() {
        for (text, offset, opens) in [
            ("hola\n", 5, true),
            ("hola\r\n", 6, true),
            ("uno\nhola\n", 9, true),
            ("hola", 7, false),
        ] {
            let mut rows = ReviewRows::from_fragments([
                fragment(text, Some((0, 4)), point(1, 0)),
                fragment("otro", Some((0, 40)), point(2, 0)),
            ]);
            let mut cursor = ReviewCursor::default();
            assert!(!cursor.locate_source(&rows, point(1, offset)));
            rows.open_line_at(point(1, offset));
            let is_found = cursor.locate_source(&rows, point(1, offset));
            assert_eq!(is_found, opens, "{text:?}");
            if opens {
                assert_eq!(cursor.read(&rows, ReviewUnit::Line), Some(""));
                assert_eq!(cursor.source_position(&rows), Some(point(1, offset)));
            }
        }
    }

    // What follows a line that was read in part is more text, and not an empty line.
    #[test]
    fn a_cut_line_does_not_open_another_one() {
        for (is_cut, opens) in [(true, false), (false, true)] {
            for caret in [5, 6] {
                let mut line = fragment("hola", None, point(1, 0));
                line.measure.is_cut = is_cut;
                let mut rows = ReviewRows::from_fragments([line]);
                rows.open_line_at(point(1, caret));
                assert_eq!(rows.get(1).is_some(), opens, "{caret}");
            }
        }
    }

    // The caret of the application and the one of the review are on the same letter after an emoji.
    #[test]
    fn a_caret_after_an_emoji_is_on_its_letter() {
        for (is_wide, places) in [(false, [1, 2]), (true, [2, 3])] {
            let mut line = fragment("🦀ab", None, point(1, 0));
            line.measure.is_wide = is_wide;
            let rows = ReviewRows::from_fragments([line]);
            let mut cursor = ReviewCursor::default();
            for (place, letter) in places.into_iter().zip(["a", "b"]) {
                assert!(cursor.locate_source(&rows, point(1, place)));
                assert_eq!(cursor.read(&rows, ReviewUnit::Character), Some(letter));
                assert_eq!(cursor.source_position(&rows), Some(point(1, place)));
            }
        }
    }

    // Keeps the logical lines and joins the runs with the same height.
    #[test]
    fn document_keeps_logical_and_visual_lines() {
        let rows = ReviewRows::from_document_fragments([
            fragment("primera línea", None, point(1, 0)),
            fragment("segunda línea", None, point(2, 0)),
            fragment("derecha", Some((70, 35)), point(3, 0)),
            fragment("izquierda", Some((20, 35)), point(4, 0)),
        ]);

        assert_eq!(rows.get(0), Some("primera línea"));
        assert_eq!(rows.get(1), Some("segunda línea"));
        assert_eq!(rows.get(2), Some("izquierda derecha"));
    }

    // Punctuation and positions are kept around the embedded link.
    #[test]
    fn embedded_spans_keep_their_source_offsets() {
        let mut link = fragment("río", None, point(2, 0));
        link.continues_line = true;
        let mut punctuation = fragment(".", None, point(1, 10));
        punctuation.continues_line = true;
        let rows = ReviewRows::from_document_fragments([
            fragment("Mirá el ", None, point(1, 1)),
            link,
            punctuation,
        ]);
        let mut cursor = ReviewCursor::default();

        assert_eq!(rows.get(0), Some("Mirá el río."));
        assert!(cursor.locate_source(&rows, point(2, 1)));
        assert_eq!(cursor.read(&rows, ReviewUnit::Character), Some("í"));
        assert!(cursor.locate_source(&rows, point(1, 10)));
        assert_eq!(cursor.read(&rows, ReviewUnit::Character), Some("."));
    }

    // Splits the bounded text without geometry and keeps the empty lines.
    #[test]
    fn splits_bounded_text_with_empty_lines() {
        let rows = ReviewRows::from_fragments([
            fragment("uno\r\n\r\ndos\n", None, point(1, 0)),
            fragment("", Some((0, 24)), point(1, 0)),
            fragment("tres", Some((0, 36)), point(1, 0)),
        ]);

        assert_eq!(rows.get(0), Some("uno"));
        assert_eq!(rows.get(1), Some(""));
        assert_eq!(rows.get(2), Some("dos"));
        assert_eq!(rows.get(3), Some(""));
        assert_eq!(rows.get(4), Some("tres"));
        assert_eq!(rows.get(5), None);
    }
}
