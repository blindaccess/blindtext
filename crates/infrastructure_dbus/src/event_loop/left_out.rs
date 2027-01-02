//! Messages that are left out, and the requests whose replies they were.

use super::{ErrorLoop, LoopDbus};
use crate::connection_input::InputConnection;
use crate::request_table::{EndRequest, classify_header};

impl LoopDbus {
    /// Ends the request whose reply was discarded. Without a deadline it would wait for ever.
    pub(super) fn end_left_out(
        &mut self,
        input_entry: &mut InputConnection<'_>,
    ) -> Result<(), ErrorLoop> {
        let Some(serial) = input_entry.take_unanswered() else {
            return Ok(());
        };
        self.end_without_answer(serial);
        self.notify_results()
    }

    /// A first message that does not fit is skipped without being stored. A request whose reply it
    /// was ends as too long, and the rest goes on. Returns `true` if it skipped one.
    pub(super) fn skip_exceeded(
        &mut self,
        input_entry: &mut InputConnection<'_>,
    ) -> Result<bool, ErrorLoop> {
        let Some(response) =
            input_entry.skip_first_exceeded(|header| header.and_then(classify_header))?
        else {
            return Ok(false);
        };
        let serial = response.map(|(serial, _)| serial);
        if let Some(serial) = serial.or_else(|| input_entry.take_unanswered()) {
            self.end_without_answer(serial);
        }
        Ok(true)
    }

    /// Ends a request whose reply was discarded.
    pub(super) fn end_without_answer(&mut self, serial: u32) {
        if let Some((loading, is_late)) = self.take_answered(serial) {
            self.deliver(
                serial,
                loading.context,
                if is_late {
                    EndRequest::Deadline
                } else {
                    EndRequest::OverLimit
                },
                0,
                loading.buffer_data,
            );
        }
    }
}
