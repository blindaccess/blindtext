//! Socket reading for the bus loop: one wakeup reads until `EAGAIN` and dispatches the batch.

use std::io;

use super::{ErrorLoop, LoopDbus, ReasonEnd};
use crate::connection_input::{ErrorInput, InputConnection, Reading};
use crate::masthead::MessageText;

/// Reads per wakeup before the loop serves commands and deadlines again.
const READS_PER_WAKEUP: usize = 64;

impl LoopDbus {
    /// Reads and dispatches until the socket would block or the read bound is reached.
    /// Returns the end reason when the peer closed the connection.
    pub(super) fn drain_socket(
        &mut self,
        input_entry: &mut InputConnection<'_>,
        signals: &mut dyn FnMut(&MessageText<'_>),
    ) -> Result<Option<ReasonEnd>, ErrorLoop> {
        for _ in 0..READS_PER_WAKEUP {
            match input_entry.read_from(&self.connection) {
                // Each reply is announced as soon as it is dispatched, ahead of later signals.
                Ok(Reading::Bytes(_)) => self.drain_contents(input_entry, signals)?,
                Ok(Reading::WithoutData) => return Ok(None),
                Ok(Reading::ClosedState) => return Ok(Some(ReasonEnd::ConnectionClosed)),
                // A close with unread data on the other side arrives as a reset.
                Err(ErrorInput::Platform(error))
                    if matches!(
                        error.kind(),
                        io::ErrorKind::ConnectionReset | io::ErrorKind::BrokenPipe
                    ) =>
                {
                    return Ok(Some(ReasonEnd::ConnectionClosed));
                }
                Err(error) => return Err(error.into()),
            }
        }
        Ok(None)
    }
}
