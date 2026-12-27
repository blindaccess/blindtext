//! Coordinates of a cell and moves by rows and columns.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TableStep {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TablePosition {
    row: i32,
    column: i32,
}

impl TablePosition {
    /// First cell of a table.
    pub const FIRST: Self = Self { row: 0, column: 0 };

    /// Accepts zero-based coordinates.
    #[must_use]
    pub const fn new(row: i32, column: i32) -> Option<Self> {
        if row >= 0 && column >= 0 {
            Some(Self { row, column })
        } else {
            None
        }
    }

    /// Returns the coordinates for the table query.
    #[must_use]
    pub const fn coordinates(self) -> (i32, i32) {
        (self.row, self.column)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TableCellSpan {
    origin: TablePosition,
    rows: i32,
    columns: i32,
}

impl TableCellSpan {
    /// Accepts a cell that spans at least one row and one column.
    #[must_use]
    pub const fn new(origin: TablePosition, rows: i32, columns: i32) -> Option<Self> {
        if rows > 0 && columns > 0 {
            Some(Self {
                origin,
                rows,
                columns,
            })
        } else {
            None
        }
    }

    /// Position that identifies the cell to the provider.
    #[must_use]
    pub const fn origin(self) -> TablePosition {
        self.origin
    }

    /// Leaves the current extent in the chosen direction.
    #[must_use]
    pub fn step(self, direction: TableStep) -> Option<TablePosition> {
        let (row, column) = self.origin.coordinates();
        match direction {
            TableStep::Left => TablePosition::new(row, column.checked_sub(1)?),
            TableStep::Right => TablePosition::new(row, column.checked_add(self.columns)?),
            TableStep::Up => TablePosition::new(row.checked_sub(1)?, column),
            TableStep::Down => TablePosition::new(row.checked_add(self.rows)?, column),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{TableCellSpan, TablePosition, TableStep};

    // The cursor leaves the full extent and respects the start of the table.
    #[test]
    fn steps_from_a_merged_cell_without_overflowing() {
        let span = TableCellSpan::new(TablePosition::FIRST, 2, 3);
        assert_eq!(
            span.and_then(|cell| cell.step(TableStep::Right)),
            TablePosition::new(0, 3)
        );
        assert_eq!(
            span.and_then(|cell| cell.step(TableStep::Down)),
            TablePosition::new(2, 0)
        );
        assert_eq!(span.and_then(|cell| cell.step(TableStep::Left)), None);
        let edge =
            TablePosition::new(i32::MAX, 0).and_then(|position| TableCellSpan::new(position, 1, 1));
        assert_eq!(edge.and_then(|cell| cell.step(TableStep::Down)), None);
    }
}
