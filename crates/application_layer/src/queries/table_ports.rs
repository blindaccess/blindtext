//! What is asked about the cells of a table.

use accessible_mirror::MAXIMUM_PATH;
use domain::{ReferenceObject, TablePosition, TextFixed};

use super::{HeaderSources, QueryRefusal, TableNavigationQuery, TableNavigationReply};

/// What can be known of that question: asks for the headers of a cell.
pub trait AskedHeaders {
    /// Name of the row header, which is empty if the table has none. Nothing if it was not read.
    #[must_use]
    fn row(&self) -> Option<&str>;

    /// Name of the column header, which is empty if the table has none. Nothing if it was not read.
    #[must_use]
    fn column(&self) -> Option<&str>;

    /// Whether some name is longer than what was kept of it.
    #[must_use]
    fn is_cut(&self) -> bool;
}

/// Asks for the headers of a cell.
pub trait HeaderQueries {
    /// Its storage, which is used again.
    type Question: Default + AskedHeaders;

    /// Requests both headers without waiting for the provider.
    fn start_table_headers(
        &mut self,
        request: &mut Self::Question,
        table: ReferenceObject<'_>,
        position: TablePosition,
        sources: HeaderSources,
    );

    /// Returns whether the two queries have already finished.
    fn advance_table_headers(
        &mut self,
        request: &mut Self::Question,
        table: ReferenceObject<'_>,
    ) -> bool;

    /// Removes the queries replaced by another shortcut.
    fn cancel_table_headers(&mut self, request: &mut Self::Question);
}

/// Asks where a cell is, and which one is in a place.
pub trait CellQueries {
    /// Its storage, which is used again.
    type Question: Default;

    /// Starts an individual query to a cell or to its table.
    /// # Errors
    /// The send failed or the application stopped being available.
    fn start_table_navigation(
        &mut self,
        request: &mut Self::Question,
        target: ReferenceObject<'_>,
        query: TableNavigationQuery,
    ) -> Result<(), QueryRefusal>;

    /// Collects the requested position or reference.
    /// # Errors
    /// The provider disconnected while its reply was awaited.
    fn advance_table_navigation(
        &mut self,
        request: &mut Self::Question,
        bus: &str,
        path: &mut TextFixed<MAXIMUM_PATH>,
    ) -> Result<TableNavigationReply, QueryRefusal>;

    /// Discards a table query replaced by a new shortcut.
    fn cancel_table_navigation(&mut self, request: &mut Self::Question);
}

/// What can be known of that question: asks for the text of a whole row.
pub trait AskedTableRow {
    /// Named cells of the row, separated by commas.
    #[must_use]
    fn text(&self) -> &str;

    /// Whether the row has more than what its text says.
    #[must_use]
    fn is_cut(&self) -> bool;

    /// How many answers have come, which tells whether the application goes on answering.
    #[must_use]
    fn answers(&self) -> u32;
}

/// Asks for the text of a whole row.
pub trait TableRowQueries {
    /// Its storage, which is used again.
    type Question: Default + AskedTableRow;

    /// Requests the number of columns before walking the row.
    fn start_table_row(
        &mut self,
        request: &mut Self::Question,
        table: ReferenceObject<'_>,
        row: i32,
    );

    /// Returns whether the row has finished being read.
    fn advance_table_row(&mut self, request: &mut Self::Question) -> bool;

    /// Leaves in the text of a row that was read only the cells that are still public.
    fn join_public_cells(&self, request: &mut Self::Question);

    /// Withdraws the row read that another shortcut made stale.
    fn cancel_table_row(&mut self, request: &mut Self::Question);
}
