//! The cells of a row that were read, until the whole row can be told.

use accessible_mirror::Question;
use domain::TextFixed;

use super::super::CAPACITY_REFERENCE;
use super::{CELL_BYTES, RequestTableRow};

/// What was read of a cell, and the places that gave it.
pub(super) struct ReadCell {
    pub(super) cell: (Question, TextFixed<CAPACITY_REFERENCE>),
    /// The paragraph that gave the text in place of the cell.
    pub(super) paragraph: Option<(Question, TextFixed<CAPACITY_REFERENCE>)>,
    pub(super) text: TextFixed<CELL_BYTES>,
}

impl RequestTableRow {
    // Keep the current cell, unless it is empty.
    pub(super) fn add_cell(&mut self) {
        let paragraph = self.paragraph_role.take();
        self.cut_cell |= std::mem::take(&mut self.is_missing);
        // its first words may be further than the spaces that fit
        self.cut_cell |= self.cell.trimmed();
        if !self.cell.as_str().trim().is_empty() {
            self.read.push(ReadCell {
                cell: (self.cell_role, self.cell_path),
                paragraph: paragraph.map(|question| (question, self.paragraph)),
                text: {
                    // half of a number would be another one, with the next cell behind it
                    let mut text = self.cell;
                    text.drop_cut_word();
                    text
                },
            });
        }
    }

    // Join the cells that are still public. They are kept, because one may change before it is said.
    pub(super) fn join_cells(&mut self, is_private: impl Fn(Question, &str) -> bool) {
        self.text.clear();
        for read in &self.read {
            let mut places = std::iter::once(&read.cell).chain(&read.paragraph);
            if places.any(|(question, path)| is_private(*question, path.as_str())) {
                continue;
            }
            let separator = if self.text.is_empty() { "" } else { ", " };
            let cell = read.text.as_str().trim();
            let _ = std::fmt::Write::write_fmt(&mut self.text, format_args!("{separator}{cell}"));
        }
        self.text.drop_cut_word();
    }
}

#[cfg(test)]
mod test_suite {
    use application_layer::queries::AskedTableRow;
    use std::fmt::Write as _;

    use super::*;

    // A cell that does not fit loses the number that was cut, and not the cells after it.
    #[test]
    fn a_number_that_was_cut_is_not_read() {
        let words = "a".repeat(CELL_BYTES - 4);
        for (number, is_whole) in [("12345", false), ("123", true)] {
            let mut row = RequestTableRow::new();
            for text in [format!("{words} {number}"), "fin".to_owned()] {
                row.cell.clear();
                let _ = row.cell.write_str(&text);
                row.add_cell();
            }
            row.join_cells(|_, _| false);
            let expected = if is_whole { " 123, fin" } else { ", fin" };
            assert_eq!(row.text(), format!("{words}{expected}"));
            assert_eq!(row.is_cut(), !is_whole);
        }
    }

    // A cell that became private while the others were read is left out, with its paragraph or not.
    #[test]
    fn only_the_public_cells_are_joined() {
        let mut row = RequestTableRow::new();
        for (path, paragraph, text) in [
            ("/a", None, "uno"),
            ("/secret", None, "testigo"),
            ("/b", Some("/secret"), "testigo"),
            ("/c", Some("/d"), "dos"),
        ] {
            row.cell_path.clear();
            row.paragraph.clear();
            row.cell.clear();
            row.cell_path.write_str(path).unwrap();
            row.paragraph
                .write_str(paragraph.unwrap_or("/secret"))
                .unwrap();
            row.cell.write_str(text).unwrap();
            row.paragraph_role = paragraph.map(|_| Question::default());
            row.add_cell();
        }
        row.join_cells(|_, path| path == "/secret");
        assert_eq!(row.text(), "uno, dos");
        row.join_cells(|_, path| path != "/c" && path != "/d");
        assert_eq!(row.text(), "dos");
    }
}
