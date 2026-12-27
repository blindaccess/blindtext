//! The messages that wait to go out, so that a request that has ended is not sent later.

use std::collections::VecDeque;
use std::ops::Range;

use ffi_linux::{Errno, WaitEpoll, send_bytes};

use super::{ErrorLoop, LoopDbus, Output, TOKEN_SOCKET};
use crate::request_table::EndRequest;

/// Messages that fit without asking for more memory. The output is almost always empty.
const USUAL_MESSAGES: usize = 256;

/// One message of the output, with the bytes of it that are left.
struct Frame {
    /// The request that it carries, or nothing if it is an answer.
    serial: Option<u32>,
    left: usize,
    is_whole: bool,
}

/// The limits of the messages in the output, in their order.
pub(super) struct Outgoing(VecDeque<Frame>);

impl Outgoing {
    pub(super) fn new() -> Self {
        Self(VecDeque::with_capacity(USUAL_MESSAGES))
    }

    pub(super) fn push(&mut self, serial: Option<u32>, length: usize) {
        self.0.push_back(Frame {
            serial,
            left: length,
            is_whole: true,
        });
    }

    // Forget the messages that went out, and note how much is left of the first one.
    fn note_sent(&mut self, mut bytes: usize) {
        while let Some(frame) = self.0.front_mut().filter(|_| bytes > 0) {
            if frame.left > bytes {
                frame.left = frame.left.saturating_sub(bytes);
                frame.is_whole = false;
                return;
            }
            bytes = bytes.saturating_sub(frame.left);
            self.0.pop_front();
        }
    }

    // Take out a request of which nothing has gone, and tell its place in the output. One that
    // went in part has to end, because the other side is already reading it.
    fn retire(&mut self, serial: u32) -> Option<Range<usize>> {
        let is_unsent = |frame: &Frame| frame.serial == Some(serial) && frame.is_whole;
        let index = self.0.iter().position(is_unsent)?;
        let start = self.0.iter().take(index).map(|frame| frame.left).sum();
        let frame = self.0.remove(index)?;
        Some(start..frame.left.saturating_add(start))
    }
}

impl LoopDbus {
    // Count a request that was written at the end of the output.
    pub(super) fn note_queued(&mut self, serial: u32, length: usize) {
        self.ready_state = self.ready_state.saturating_add(length);
        self.outgoing.push(Some(serial), length);
    }

    // Take a request that has ended out of what is still to be sent.
    pub(super) fn retire_unsent(&mut self, serial: u32) {
        if let Some(place) = self.outgoing.retire(serial) {
            self.output_result
                .copy_within(place.end..self.ready_state, place.start);
            self.ready_state = self.ready_state.saturating_sub(place.len());
        }
    }

    pub(super) fn cancel(&mut self, serial: u32) {
        // If it has already finished, its result has already come out or will come out through the
        // normal path.
        if let Some(loading) = self.table.finish_work(serial) {
            self.retire_unsent(serial);
            self.deliver(
                serial,
                loading.context,
                EndRequest::CancelledRequest,
                0,
                loading.buffer_data,
            );
        }
    }

    /// Sends what is pending. If the socket does not accept everything, it leaves the rest at the
    /// front of the buffer and requests `EPOLLOUT`; when the buffer empties, it removes that
    /// request.
    pub(super) fn empty_output(
        &mut self,
        wait_period: &WaitEpoll,
        writing_assembled: &mut bool,
    ) -> Result<Output, ErrorLoop> {
        let mut delivered_message = 0;
        while delivered_message < self.ready_state {
            let project_data = self
                .output_result
                .get(delivered_message..self.ready_state)
                .unwrap_or_default();
            match send_bytes(self.connection.as_fd(), project_data) {
                Ok(0) | Err(Errno::AGAIN) => break,
                Ok(quantity) => delivered_message = delivered_message.saturating_add(quantity),
                Err(Errno::INTR) => {}
                Err(Errno::PIPE | Errno::CONNRESET) => return Ok(Output::ClosedState),
                Err(error) => return Err(error.into()),
            }
        }
        if delivered_message > 0 {
            self.output_result
                .copy_within(delivered_message..self.ready_state, 0);
            self.ready_state = self.ready_state.saturating_sub(delivered_message);
            self.outgoing.note_sent(delivered_message);
        }
        let pending = self.ready_state > 0;
        if pending != *writing_assembled {
            wait_period.change(self.connection.as_fd(), TOKEN_SOCKET, pending)?;
            *writing_assembled = pending;
        }
        self.confirm_method_replies();
        Ok(Output::Open)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Only what nobody has begun to read can be taken out.
    #[test]
    fn a_message_is_taken_out_only_if_nothing_of_it_went() {
        let mut outgoing = Outgoing::new();
        for (serial, length) in [(Some(1), 10), (Some(2), 20), (None, 5), (Some(3), 30)] {
            outgoing.push(serial, length);
        }
        assert_eq!(outgoing.retire(2), Some(10..30));
        assert_eq!(outgoing.retire(2), None);
        outgoing.note_sent(12);
        // the first one is gone and the answer is half sent
        assert_eq!(outgoing.retire(1), None);
        assert_eq!(outgoing.retire(3), Some(3..33));
        outgoing.note_sent(3);
        assert!(outgoing.0.is_empty());
    }

    #[test]
    fn a_request_that_went_in_part_stays() {
        let mut outgoing = Outgoing::new();
        outgoing.push(Some(1), 10);
        outgoing.push(Some(2), 10);
        outgoing.note_sent(4);
        assert_eq!(outgoing.retire(1), None);
        assert_eq!(outgoing.retire(2), Some(6..16));
    }

    // Answers every call but the first one.
    #[cfg(target_os = "linux")]
    struct Answering;

    #[cfg(target_os = "linux")]
    impl crate::MethodResponder for Answering {
        fn reply(
            &mut self,
            message: &crate::MessageText<'_>,
            output: &mut [u8],
            serial: u32,
        ) -> Result<usize, crate::ErrorCable> {
            let call = message.masthead().fixed.serial;
            if call == 1 {
                return Ok(0);
            }
            message_of(crate::TypeMessage::ReturnMethod, serial, Some(call), output)
        }

        fn replies_flushed(&mut self) {}
    }

    // A message without a body.
    #[cfg(target_os = "linux")]
    fn message_of(
        kind: crate::TypeMessage,
        serial: u32,
        serial_response: Option<u32>,
        output: &mut [u8],
    ) -> Result<usize, crate::ErrorCable> {
        let mut fields = crate::DataFields {
            serial_response,
            ..crate::DataFields::default()
        };
        if serial_response.is_none() {
            fields.file_path = Some(crate::DirectoryPath::new_instance(b"/").unwrap());
            fields.member = Some(crate::StringValue::of_text("Ping"));
        }
        let (order, flags) = (crate::OrderBytes::Small, crate::Flags::default());
        let message = crate::WriterMessage::new_item(output, order, kind, flags, serial, &fields)?;
        Ok(message.complete()?.len())
    }

    // Calls that nobody answers leave nothing in the queue, and the next answer goes out as usual.
    #[cfg(target_os = "linux")]
    #[test]
    fn ignored_calls_leave_nothing_to_send() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("bus.sock");
        let server = std::os::unix::net::UnixListener::bind(&path).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let address = format!("unix:path={}", path.display());
        let mut connection =
            crate::ConnectionUnix::establish_connection(&address, deadline).unwrap();
        let _peer = server.accept().unwrap();
        assert!(connection.confirm_connection().unwrap());
        let mut storage = [0_u8; 256];
        let reception = crate::Reception::new_instance(&mut storage);
        let input = crate::InputConnection::new_instance(reception, false);
        let configuration = super::super::ConfigurationLoop::default();
        let (mut event_loop, _client) =
            LoopDbus::new_item(configuration, connection, &input).unwrap();
        event_loop.methods = Some(super::super::incoming_methods::IncomingMethods::new(
            Answering,
        ));
        let mut call = [0_u8; 256];
        let mut dispatch = |event_loop: &mut LoopDbus, serial| {
            let length =
                message_of(crate::TypeMessage::CallMethod, serial, None, &mut call).unwrap();
            let message = crate::MessageText::decode_message(&call[..length]).unwrap();
            event_loop.dispatch_incoming(&message, &mut |_| {});
        };
        for _ in 0..1_000 {
            dispatch(&mut event_loop, 1);
        }
        assert_eq!(
            (event_loop.outgoing.0.len(), event_loop.ready_state),
            (0, 0)
        );
        dispatch(&mut event_loop, 2);
        assert_eq!(event_loop.outgoing.0.len(), 1);
        let answer = &event_loop.output_result[..event_loop.ready_state];
        let answer = crate::MessageText::decode_message(answer).unwrap();
        assert_eq!(answer.masthead().fixed.serial, 1 << 31);
    }
}
