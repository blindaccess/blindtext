//! Reads the whole row when changing rows if the mode asks for it.

use crate::LoopError;
use application_layer::queries::{AskedTableRow, TableRowQueries};
use std::fmt::Write as _;

use crate::applications::RequestTableRow;
use domain::ObjectAddress;
use messages::screen_reader::{object_navigation_unavailable, table_row_cut, table_row_reading};
use messages::write_reader_text;

use super::super::super::super::cut_text::write_or_notice;
use super::ReaderLoop;

pub(super) struct RowReading {
    request: RequestTableRow,
    cause: u32,
}

impl ReaderLoop {
    // Toggles between saying the cell or the whole row.
    pub(super) fn toggle_row_reading(&mut self) -> Result<(), LoopError> {
        let cause = self.origin_state.of_source(self.indicator.now_ns());
        let table = &mut self.commands.navigation.table;
        table.whole_rows = !table.whole_rows;
        let notice = table_row_reading(table.whole_rows, self.language);
        self.phrase.clear();
        let _ = self.phrase.write_str(notice);
        self.say_response_command(cause)
    }

    // Requests the row's names without waiting for the table.
    pub(super) fn start_row_reading(&mut self, table: &ObjectAddress, row: i32, cause: u32) {
        let mut request = RequestTableRow::default();
        self.live
            .service()
            .start_table_row(&mut request, table.as_reference(), row);
        self.commands.navigation.table.row_reading = Some(Box::new(RowReading { request, cause }));
    }

    // Says the row when all its cells have finished.
    pub(super) fn advance_row_reading(&mut self) -> Result<(), LoopError> {
        let Some(mut reading) = self.commands.navigation.table.row_reading.take() else {
            return Ok(());
        };
        if !self.live.service().advance_table_row(&mut reading.request) {
            self.commands.navigation.table.row_reading = Some(reading);
            return Ok(());
        }
        let language = self.language;
        self.phrase.clear();
        let text = reading.request.text();
        if text.is_empty() {
            let _ = self
                .phrase
                .write_str(object_navigation_unavailable(language));
        } else {
            let _ = write_or_notice(
                &mut self.phrase,
                (text, reading.request.is_cut()),
                table_row_cut(language),
                |phrase, part| write_reader_text(phrase, part, language),
            );
        }
        self.say_response_command(reading.cause)
    }

    // Withdraws the row read that another shortcut made stale.
    pub(super) fn cancel_row_reading(&mut self) {
        if let Some(mut reading) = self.commands.navigation.table.row_reading.take() {
            self.live.service().cancel_table_row(&mut reading.request);
        }
    }
}
