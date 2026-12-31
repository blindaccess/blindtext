//! Says the headers without moving the review point.

use std::fmt::Write as _;

use crate::applications::RequestTableHeaders;
use application_layer::queries::{AskedHeaders, HeaderQueries, HeaderSources};
use domain::{ObjectAddress, TablePosition};
use messages::screen_reader::{
    DynamicHeadersNotice, text_cut, write_dynamic_headers, write_table_headers,
};

use super::{Answer, Desk, Navigator};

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

impl Navigator {
    // Starts the search for the two headers of the current position.
    pub(super) fn start_header_visit(
        &mut self,
        desk: &mut Desk,
        table: &ObjectAddress,
        position: TablePosition,
        cause: u32,
    ) {
        let mut request = RequestTableHeaders::default();
        let sources = self.fixed_headers(table);
        desk.live.service().start_table_headers(
            &mut request,
            table.as_reference(),
            position,
            sources,
        );
        self.table.headers = Some(Box::new(HeaderVisit {
            request,
            table: *table,
            cause,
        }));
    }

    // Presents the names when the query finishes, even if one is missing.
    pub(super) fn advance_header_visit(&mut self, desk: &mut Desk) -> Answer {
        let Some(mut visit) = self.table.headers.take() else {
            return Answer::Nothing;
        };
        if !desk
            .live
            .service()
            .advance_table_headers(&mut visit.request, visit.table.as_reference())
        {
            self.table.headers = Some(visit);
            return Answer::Nothing;
        }
        desk.phrase.clear();
        let _ = write_table_headers(
            &mut desk.phrase,
            visit.request.row(),
            visit.request.column(),
            desk.language,
        );
        if visit.request.is_cut() {
            let _ = write!(desk.phrase, " {}", text_cut(desk.language));
        }
        Answer::Phrase(visit.cause)
    }

    // Returns the headers pinned only for the same table.
    fn fixed_headers(&self, table: &ObjectAddress) -> HeaderSources {
        self.table
            .fixed
            .as_ref()
            .filter(|fixed| fixed.table == *table)
            .map_or_else(HeaderSources::default, |fixed| fixed.sources)
    }

    // Pins the cell's row or column; repeating on the same one removes it.
    pub(super) fn fix_headers(
        &mut self,
        desk: &mut Desk,
        table: &ObjectAddress,
        position: TablePosition,
        kind: FixedKind,
        cause: u32,
    ) -> Answer {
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
        self.table.fixed = Some(FixedHeaders {
            table: *table,
            sources,
        });
        desk.phrase.clear();
        let _ = write_dynamic_headers(&mut desk.phrase, notice, desk.language);
        Answer::Phrase(cause)
    }

    // Prevents an earlier reply from being announced after another shortcut.
    pub(super) fn cancel_header_visit(&mut self, desk: &mut Desk) {
        if let Some(mut visit) = self.table.headers.take() {
            desk.live.service().cancel_table_headers(&mut visit.request);
        }
    }
}

// Counts from one for the speech.
fn ordinal(index: i32) -> usize {
    usize::try_from(index).map_or(0, |index| index + 1)
}
