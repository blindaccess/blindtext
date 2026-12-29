//! What is asked about a table.

use domain::{TableCellSpan, TablePosition};

/// Row and column that the user pinned as headers; `None` uses the provider's.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct HeaderSources {
    pub column_headers_row: Option<i32>,
    pub row_headers_column: Option<i32>,
}

/// What is asked to go through a table.
#[derive(Clone, Copy)]
pub enum TableNavigationQuery {
    ReadCellPosition,
    CellAt(TablePosition),
}

/// How that question goes.
pub enum TableNavigationReply {
    Pending,
    Position(TableCellSpan),
    CellFound,
    /// The table has no cell there.
    Missing,
    Unavailable,
}
