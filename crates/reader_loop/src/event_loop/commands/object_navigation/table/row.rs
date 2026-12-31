//! Reads the whole row when changing rows if the mode asks for it.

use std::fmt::Write as _;

use crate::applications::RequestTableRow;
use domain::ObjectAddress;
use messages::screen_reader::{object_navigation_unavailable, table_row_cut, table_row_reading};
use messages::write_reader_text;

use super::{Answer, Desk, Navigator};
use application_layer::{
    cut_text::write_or_notice,
    queries::{AskedTableRow, TableRowQueries},
};

pub(super) struct RowReading {
    request: RequestTableRow,
    cause: u32,
}

impl Navigator {
    // Toggles between saying the cell or the whole row.
    pub(super) fn toggle_row_reading(&mut self, desk: &mut Desk) -> Answer {
        let cause = desk.new_cause();
        let table = &mut self.table;
        table.whole_rows = !table.whole_rows;
        let notice = table_row_reading(table.whole_rows, desk.language);
        desk.phrase.clear();
        let _ = desk.phrase.write_str(notice);
        Answer::Phrase(cause)
    }

    // Requests the row's names without waiting for the table.
    pub(super) fn start_row_reading(
        &mut self,
        desk: &mut Desk,
        table: &ObjectAddress,
        row: i32,
        cause: u32,
    ) {
        let mut request = RequestTableRow::default();
        desk.live
            .service()
            .start_table_row(&mut request, table.as_reference(), row);
        self.table.row_reading = Some(Box::new(RowReading { request, cause }));
    }

    // Says the row when all its cells have finished.
    pub(super) fn advance_row_reading(&mut self, desk: &mut Desk) -> Answer {
        let Some(mut reading) = self.table.row_reading.take() else {
            return Answer::Nothing;
        };
        if !desk.live.service().advance_table_row(&mut reading.request) {
            self.table.row_reading = Some(reading);
            return Answer::Nothing;
        }
        let language = desk.language;
        desk.phrase.clear();
        let text = reading.request.text();
        if text.is_empty() {
            let _ = desk
                .phrase
                .write_str(object_navigation_unavailable(language));
        } else {
            let _ = write_or_notice(
                &mut desk.phrase,
                (text, reading.request.is_cut()),
                table_row_cut(language),
                |phrase, part| write_reader_text(phrase, part, language),
            );
        }
        Answer::Phrase(reading.cause)
    }

    // Withdraws the row read that another shortcut made stale.
    pub(super) fn cancel_row_reading(&mut self, desk: &mut Desk) {
        if let Some(mut reading) = self.table.row_reading.take() {
            desk.live.service().cancel_table_row(&mut reading.request);
        }
    }
}
