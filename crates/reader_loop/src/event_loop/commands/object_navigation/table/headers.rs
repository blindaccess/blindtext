//! Says the headers without moving the review point.

use crate::LoopError;
use std::fmt::Write as _;

use crate::applications::RequestTableHeaders;
use application_layer::queries::{AskedHeaders, HeaderQueries, HeaderSources};
use domain::{ObjectAddress, TablePosition};
use messages::screen_reader::{
    DynamicHeadersNotice, text_cut, write_dynamic_headers, write_table_headers,
};

use super::ReaderLoop;

#[derive(Clone, Copy)]
pub(super) enum FixedKind {
    ColumnHeaders,
    RowHeaders,
}

pub(super) struct FixedHeaders {
    table: ObjectAddress,
    sources: HeaderSources,
}

pub(super) struct HeaderVisit {
    request: RequestTableHeaders,
    table: ObjectAddress,
    cause: u32,
}

impl ReaderLoop {
    // Starts the search for the two headers of the current position.
    pub(super) fn start_header_visit(
        &mut self,
        table: &ObjectAddress,
        position: TablePosition,
        cause: u32,
    ) {
        let mut request = RequestTableHeaders::default();
        let sources = self.fixed_headers(table);
        self.live.service().start_table_headers(
            &mut request,
            table.as_reference(),
            position,
            sources,
        );
        self.commands.navigation.table.headers = Some(Box::new(HeaderVisit {
            request,
            table: *table,
            cause,
        }));
    }

    // Presents the names when the query finishes, even if one is missing.
    pub(super) fn advance_header_visit(&mut self) -> Result<(), LoopError> {
        let Some(mut visit) = self.commands.navigation.table.headers.take() else {
            return Ok(());
        };
        if !self
            .live
            .service()
            .advance_table_headers(&mut visit.request, visit.table.as_reference())
        {
            self.commands.navigation.table.headers = Some(visit);
            return Ok(());
        }
        self.phrase.clear();
        let _ = write_table_headers(
            &mut self.phrase,
            visit.request.row(),
            visit.request.column(),
            self.language,
        );
        if visit.request.is_cut() {
            let _ = write!(self.phrase, " {}", text_cut(self.language));
        }
        self.say_response_command(visit.cause)
    }

    // Returns the headers pinned only for the same table.
    fn fixed_headers(&self, table: &ObjectAddress) -> HeaderSources {
        self.commands
            .navigation
            .table
            .fixed
            .as_ref()
            .filter(|fixed| fixed.table == *table)
            .map_or_else(HeaderSources::default, |fixed| fixed.sources)
    }

    // Pins the cell's row or column; repeating on the same one removes it.
    pub(super) fn fix_headers(
        &mut self,
        table: &ObjectAddress,
        position: TablePosition,
        kind: FixedKind,
        cause: u32,
    ) -> Result<(), LoopError> {
        let mut sources = self.fixed_headers(table);
        let (row, column) = position.coordinates();
        let notice = match kind {
            FixedKind::ColumnHeaders if sources.column_headers_row == Some(row) => {
                sources.column_headers_row = None;
                DynamicHeadersNotice::ColumnHeadersCleared
            }
            FixedKind::ColumnHeaders => {
                sources.column_headers_row = Some(row);
                DynamicHeadersNotice::ColumnHeadersRow(ordinal(row))
            }
            FixedKind::RowHeaders if sources.row_headers_column == Some(column) => {
                sources.row_headers_column = None;
                DynamicHeadersNotice::RowHeadersCleared
            }
            FixedKind::RowHeaders => {
                sources.row_headers_column = Some(column);
                DynamicHeadersNotice::RowHeadersColumn(ordinal(column))
            }
        };
        self.commands.navigation.table.fixed = Some(FixedHeaders {
            table: *table,
            sources,
        });
        self.phrase.clear();
        let _ = write_dynamic_headers(&mut self.phrase, notice, self.language);
        self.say_response_command(cause)
    }

    // Prevents an earlier reply from being announced after another shortcut.
    pub(super) fn cancel_header_visit(&mut self) {
        if let Some(mut visit) = self.commands.navigation.table.headers.take() {
            self.live.service().cancel_table_headers(&mut visit.request);
        }
    }
}

// Counts from one for the speech.
fn ordinal(index: i32) -> usize {
    usize::try_from(index).map_or(0, |index| index + 1)
}
