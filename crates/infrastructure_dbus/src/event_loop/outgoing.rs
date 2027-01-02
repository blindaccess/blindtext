//! The messages that wait to go out, so that a request that has ended is not sent later.

use std::collections::VecDeque;
use std::ops::Range;
use std::os::fd::BorrowedFd;

use ffi_linux::{Errno, WaitEpoll, send_bytes};

use super::{ErrorLoop, LoopDbus, Output, TOKEN_SOCKET};
use crate::request_table::EndRequest;

/// Messages that fit without asking for more memory. The output is almost always empty.
const USUAL_MESSAGES: usize = 256;

/// What a message of the output is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Carried {
    Request(u32),
    /// The answer of the responder, which waits to know that it went out.
    Answer,
    /// A refusal of the loop, of which the responder knows nothing.
    Refusal,
}

/// One message of the output, with the bytes of it that are left.
struct Frame {
    carried: Carried,
    left: usize,
    is_whole: bool,
}

/// The limits of the messages in the output, in their order.
pub(super) struct Outgoing(VecDeque<Frame>);

impl Outgoing {
    pub(super) fn new() -> Self {
        Self(VecDeque::with_capacity(USUAL_MESSAGES))
    }

    pub(super) fn push(&mut self, carried: Carried, length: usize) {
        self.0.push_back(Frame {
            carried,
            left: length,
            is_whole: true,
        });
    }

    // Forget the messages that went out, and note how much is left of the first one. Gives how many
    // answers of the responder are gone.
    fn note_sent(&mut self, mut bytes: usize) -> usize {
        let mut answers = 0_usize;
        while let Some(frame) = self.0.front_mut().filter(|_| bytes > 0) {
            if frame.left > bytes {
                frame.left = frame.left.saturating_sub(bytes);
                frame.is_whole = false;
                return answers;
            }
            bytes = bytes.saturating_sub(frame.left);
            answers = answers.saturating_add(usize::from(frame.carried == Carried::Answer));
            self.0.pop_front();
        }
        answers
    }

    // Take out a request of which nothing has gone, and tell its place in the output. One that
    // went in part has to end, because the other side is already reading it.
    fn retire(&mut self, serial: u32) -> Option<Range<usize>> {
        let is_unsent = |frame: &Frame| frame.carried == Carried::Request(serial) && frame.is_whole;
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
        self.outgoing.push(Carried::Request(serial), length);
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
        if let Some(request) = self.retire_waiting(serial) {
            self.deliver(
                serial,
                request.context,
                EndRequest::CancelledRequest,
                0,
                request.buffer_data,
            );
            return;
        }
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
        let state = self.send_ready(|socket, bytes| send_bytes(socket, bytes))?;
        if state == Output::ClosedState {
            return Ok(state);
        }
        self.answer_held();
        let pending = self.ready_state > 0;
        if pending != *writing_assembled {
            wait_period.change(self.connection.as_fd(), TOKEN_SOCKET, pending)?;
            *writing_assembled = pending;
        }
        Ok(state)
    }

    // Hand the output to `send` while it accepts it, and keep only what it did not take.
    fn send_ready(
        &mut self,
        mut send: impl FnMut(BorrowedFd<'_>, &[u8]) -> Result<usize, Errno>,
    ) -> Result<Output, ErrorLoop> {
        let mut delivered_message = 0;
        let mut state = Ok(Output::Open);
        while delivered_message < self.ready_state {
            let project_data = self
                .output_result
                .get(delivered_message..self.ready_state)
                .unwrap_or_default();
            match send(self.connection.as_fd(), project_data) {
                Ok(0) | Err(Errno::AGAIN) => break,
                Ok(quantity) => delivered_message = delivered_message.saturating_add(quantity),
                Err(Errno::INTR) => {}
                Err(Errno::PIPE | Errno::CONNRESET) => {
                    state = Ok(Output::ClosedState);
                    break;
                }
                // what went out before it still has to be confirmed
                Err(error) => {
                    state = Err(error.into());
                    break;
                }
            }
        }
        if delivered_message > 0 {
            self.output_result
                .copy_within(delivered_message..self.ready_state, 0);
            self.ready_state = self.ready_state.saturating_sub(delivered_message);
            // what went out is confirmed also if the connection has just ended
            let answers = self.outgoing.note_sent(delivered_message);
            self.confirm_method_replies(answers);
        }
        state
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Only what nobody has begun to read can be taken out.
    #[test]
    fn a_message_is_taken_out_only_if_nothing_of_it_went() {
        let mut outgoing = Outgoing::new();
        for (carried, length) in [
            (Carried::Request(1), 10),
            (Carried::Request(2), 20),
            (Carried::Answer, 5),
            (Carried::Request(3), 30),
        ] {
            outgoing.push(carried, length);
        }
        assert_eq!(outgoing.retire(2), Some(10..30));
        assert_eq!(outgoing.retire(2), None);
        assert_eq!(outgoing.note_sent(12), 0);
        // the first one is gone and the answer is half sent
        assert_eq!(outgoing.retire(1), None);
        assert_eq!(outgoing.retire(3), Some(3..33));
        assert_eq!(outgoing.note_sent(3), 1);
        assert!(outgoing.0.is_empty());
        // an answer is confirmed when it is gone, whatever happens to the ones after it
        for length in [10, 20, 5] {
            outgoing.push(Carried::Answer, length);
        }
        assert_eq!(outgoing.note_sent(12), 1);
        assert_eq!(outgoing.note_sent(23), 2);
    }

    // The responder does not know the refusals, and one of them is not the answer that it waits for.
    #[test]
    fn a_refusal_that_goes_out_confirms_no_answer() {
        let mut outgoing = Outgoing::new();
        outgoing.push(Carried::Refusal, 10);
        outgoing.push(Carried::Answer, 20);
        for (bytes, answers) in [(10, 0), (5, 0), (15, 1)] {
            assert_eq!(outgoing.note_sent(bytes), answers);
        }
    }

    #[test]
    fn a_request_that_went_in_part_stays() {
        let mut outgoing = Outgoing::new();
        outgoing.push(Carried::Request(1), 10);
        outgoing.push(Carried::Request(2), 10);
        assert_eq!(outgoing.note_sent(4), 0);
        assert_eq!(outgoing.retire(1), None);
        assert_eq!(outgoing.retire(2), Some(6..16));
    }

    // Answers every call but the first one, and counts the answers that went out.
    #[cfg(target_os = "linux")]
    #[derive(Default)]
    struct Answering(std::sync::Arc<std::sync::atomic::AtomicUsize>);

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

        fn replies_sent(&mut self, count: usize) {
            self.0
                .fetch_add(count, std::sync::atomic::Ordering::Relaxed);
        }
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
            fields.path = Some(crate::DirectoryPath::new(b"/").unwrap());
            fields.member = Some(crate::StringValue::of_text("Ping"));
        }
        let (order, flags) = (crate::OrderBytes::Small, crate::Flags::default());
        let message = crate::WriterMessage::new(output, order, (kind, flags), serial, &fields)?;
        Ok(message.complete()?.len())
    }

    // A loop that nobody runs, its client and the other side of its connection.
    #[cfg(target_os = "linux")]
    fn event_loop() -> (LoopDbus, crate::ClientLoop, std::os::unix::net::UnixStream) {
        event_loop_with(super::super::ConfigurationLoop::default())
    }

    #[cfg(target_os = "linux")]
    fn event_loop_with(
        configuration: super::super::ConfigurationLoop,
    ) -> (LoopDbus, crate::ClientLoop, std::os::unix::net::UnixStream) {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("bus.sock");
        let server = std::os::unix::net::UnixListener::bind(&path).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let address = crate::direction_value::unix_path_address(&path);
        let mut connection =
            crate::ConnectionUnix::establish_connection(&address, deadline).unwrap();
        let (peer, _) = server.accept().unwrap();
        assert!(connection.confirm_connection().unwrap());
        let mut storage = [0_u8; 256];
        let reception = crate::Reception::new(&mut storage);
        let input = crate::InputConnection::new(reception, false);
        let (event_loop, client) = LoopDbus::new(configuration, connection, &input).unwrap();
        (event_loop, client, peer)
    }

    #[cfg(target_os = "linux")]
    fn ask(
        client: &mut crate::ClientLoop,
        context: u64,
        time: Option<u64>,
    ) -> crate::IdentifierRequest {
        let time = time.map(std::time::Duration::from_millis);
        client
            .send_request(context, time, |buffer, serial| {
                message_of(crate::TypeMessage::CallMethod, serial, None, buffer)
            })
            .unwrap()
    }

    #[cfg(target_os = "linux")]
    fn ended(client: &mut crate::ClientLoop) -> Vec<(u64, EndRequest)> {
        let mut ended = Vec::new();
        client.gather(|request| ended.push((request.context(), request.end_point())));
        ended
    }

    // A write that takes a part of a message and then finds no room loses and repeats nothing.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_partial_write_goes_on_where_it_stopped() {
        let mut partial = 0;
        for step in 1..200 {
            let (mut event_loop, mut client, _peer) = event_loop();
            for context in 0..3 {
                ask(&mut client, context, None);
            }
            assert!(!event_loop.handle_commands());
            let expected = event_loop.output_result[..event_loop.ready_state].to_vec();
            let mut wire = Vec::new();
            while event_loop.ready_state > 0 {
                let pending = event_loop.ready_state;
                let mut is_full = false;
                let state = event_loop.send_ready(|_, bytes| {
                    if std::mem::replace(&mut is_full, true) {
                        return Err(Errno::AGAIN);
                    }
                    let taken = step.min(bytes.len());
                    wire.extend_from_slice(&bytes[..taken]);
                    Ok(taken)
                });
                assert!(matches!(state, Ok(Output::Open)));
                assert_eq!(event_loop.ready_state, pending - step.min(pending));
                partial += usize::from(event_loop.outgoing.0.front().is_some_and(|f| !f.is_whole));
            }
            assert_eq!(wire, expected, "{step}");
        }
        assert!(partial > 0, "no write stopped inside a message");
    }

    // The cancellation of an abandoned request does not fit behind it. Nobody answers it, and its slot is
    // free all the same for the next one.
    #[cfg(target_os = "linux")]
    #[test]
    fn an_abandoned_request_gives_its_slot_back() {
        let (mut event_loop, mut client, _peer) =
            event_loop_with(super::super::ConfigurationLoop {
                requests: 1,
                orders: 1,
                ..super::super::ConfigurationLoop::default()
            });
        let first = ask(&mut client, 1, None);
        client.abandon(first);
        assert!(!event_loop.handle_commands());
        // looking for results sends what did not fit
        assert_eq!(ended(&mut client), []);
        assert!(!event_loop.handle_commands());
        let second = ask(&mut client, 2, None);
        assert_ne!(first.serial(), second.serial());
        assert!(!event_loop.handle_commands());
        // an answer that was discarded ends its request too
        event_loop.end_without_answer(second.serial());
        assert_eq!(ended(&mut client), [(2, EndRequest::OverLimit)]);
        ask(&mut client, 3, None);
    }

    // Tells how many answers were confirmed.
    #[cfg(target_os = "linux")]
    struct Counting(std::sync::Arc<std::sync::atomic::AtomicUsize>);

    #[cfg(target_os = "linux")]
    impl crate::MethodResponder for Counting {
        fn reply(
            &mut self,
            _message: &crate::MessageText<'_>,
            _output: &mut [u8],
            _serial: u32,
        ) -> Result<usize, crate::ErrorCable> {
            Ok(0)
        }

        fn replies_sent(&mut self, count: usize) {
            self.0
                .fetch_add(count, std::sync::atomic::Ordering::Relaxed);
        }
    }

    // The system has no memory for the second answer, and the first one has already gone.
    #[cfg(target_os = "linux")]
    #[test]
    fn an_answer_that_went_out_is_confirmed_before_a_failure() {
        let (mut event_loop, _client, _peer) = event_loop();
        let confirmed = std::sync::Arc::default();
        let methods = Counting(std::sync::Arc::clone(&confirmed));
        event_loop.methods = Some(super::super::incoming_methods::IncomingMethods::new(
            methods,
        ));
        for _ in 0..2 {
            event_loop.outgoing.push(Carried::Answer, 10);
            event_loop.ready_state += 10;
        }
        let mut answers = [Ok(10), Err(Errno::NOMEM)].into_iter();
        let outcome = event_loop.send_ready(|_, _| answers.next().unwrap());
        assert!(outcome.is_err());
        assert_eq!(confirmed.load(std::sync::atomic::Ordering::Relaxed), 1);
        assert_eq!(event_loop.ready_state, 10);
    }

    // While nothing can go out, a short request ends in its time behind a long one, and the long
    // one can be cancelled and the loop closed.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_full_output_holds_no_deadline_and_no_cancellation() {
        let (mut event_loop, mut client, _peer) = event_loop();
        let full = event_loop.output_result.len();
        event_loop.note_queued(u32::MAX, full);
        let long = ask(&mut client, 1, None);
        ask(&mut client, 2, Some(60_000));
        assert!(!event_loop.handle_commands());
        // neither of them went out, and the time of the short one passes while it waits
        assert_eq!(event_loop.waiting.len(), 2);
        assert_eq!(event_loop.table.pending_items(), 0);
        event_loop.expire_at(std::time::Instant::now() + std::time::Duration::from_secs(61));
        assert_eq!(ended(&mut client), [(2, EndRequest::Deadline)]);
        client.cancel(long).unwrap();
        assert!(!event_loop.handle_commands());
        assert_eq!(ended(&mut client), [(1, EndRequest::CancelledRequest)]);
        client.shut().unwrap();
        assert!(event_loop.handle_commands());
    }

    // An answer that comes after its time does not win because the clock was looked at later.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_late_answer_is_not_an_answer() {
        let (mut event_loop, mut client, _peer) = event_loop();
        let mut buffer = [0_u8; 256];
        for (context, is_late, end) in [
            (1, true, EndRequest::Deadline),
            (2, false, EndRequest::Response),
        ] {
            let serial = ask(&mut client, context, Some(60_000)).serial();
            assert!(!event_loop.handle_commands());
            // the request is on its way, and only the answer comes too late
            assert_eq!(event_loop.table.pending_items(), 1);
            if is_late {
                event_loop
                    .table
                    .set_expiry(serial, std::time::Instant::now());
            }
            let kind = crate::TypeMessage::ReturnMethod;
            let length = message_of(kind, 1, Some(serial), &mut buffer).unwrap();
            let answer = crate::MessageText::decode_message(&buffer[..length]).unwrap();
            event_loop.dispatch(&answer, &mut |_| {});
            event_loop.expire_deadlines();
            assert_eq!(ended(&mut client), [(context, end)]);
        }
    }

    // A call whose answer does not fit is answered when there is room.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_call_without_room_waits_for_its_answer() {
        let (mut event_loop, _client, _peer) = event_loop();
        event_loop.methods = Some(super::super::incoming_methods::IncomingMethods::new(
            Answering::default(),
        ));
        let full = event_loop.output_result.len();
        event_loop.note_queued(u32::MAX, full);
        let mut call = [0_u8; 256];
        for serial in [2, 3] {
            let kind = crate::TypeMessage::CallMethod;
            let length = message_of(kind, serial, None, &mut call).unwrap();
            let message = crate::MessageText::decode_message(&call[..length]).unwrap();
            event_loop.dispatch_incoming(&message, &mut |_| {});
        }
        assert_eq!(event_loop.outgoing.0.len(), 1);
        event_loop.retire_unsent(u32::MAX);
        event_loop.answer_held();
        assert_eq!(event_loop.outgoing.0.len(), 2);
        let answer = &event_loop.output_result[..event_loop.ready_state];
        let answer = crate::MessageText::decode_message(answer).unwrap();
        assert_eq!(answer.masthead().data_fields.serial_response, Some(2));
    }

    // Sends the 64 answers and then the refusals, of which the service knows nothing.
    #[cfg(target_os = "linux")]
    fn check_confirmed(event_loop: &mut LoopDbus, confirmed: &std::sync::atomic::AtomicUsize) {
        let own: usize = event_loop.outgoing.0.iter().take(64).map(|f| f.left).sum();
        let mut pieces = [Ok(own), Err(Errno::AGAIN)].into_iter();
        for _ in 0..2 {
            let state = event_loop.send_ready(|_, _| pieces.next().unwrap());
            assert!(matches!(state, Ok(Output::Open)));
            assert_eq!(confirmed.load(std::sync::atomic::Ordering::Relaxed), 64);
            let refusals = event_loop.ready_state;
            pieces = [Ok(refusals), Err(Errno::AGAIN)].into_iter();
        }
        assert_eq!(event_loop.ready_state, 0);
    }

    // When too many calls wait, the next ones are refused in their turn, and nobody waits for ever.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_flood_of_calls_is_answered_whole() {
        let (mut event_loop, _client, _peer) = event_loop();
        let confirmed = std::sync::Arc::default();
        let responder = Answering(std::sync::Arc::clone(&confirmed));
        let methods = super::super::incoming_methods::IncomingMethods::new(responder);
        event_loop.methods = Some(methods);
        let full = event_loop.output_result.len();
        event_loop.note_queued(u32::MAX, full);
        let mut call = [0_u8; 256];
        let calls = 2..70;
        for serial in calls.clone() {
            let mut fields = crate::DataFields::call_method(
                None,
                crate::DirectoryPath::new(b"/").unwrap(),
                "org.example.Test",
                "Ping",
                crate::MethodSignature::new(b"").unwrap(),
            );
            fields.sender = Some(crate::StringValue::of_text(":1.9"));
            let order = crate::OrderBytes::Small;
            let message =
                crate::WriterMessage::call_method(&mut call, order, serial, &fields).unwrap();
            let length = message.complete().unwrap().len();
            let message = crate::MessageText::decode_message(&call[..length]).unwrap();
            event_loop.dispatch_incoming(&message, &mut |_| {});
        }
        event_loop.retire_unsent(u32::MAX);
        event_loop.answer_held();
        let mut rest = &event_loop.output_result[..event_loop.ready_state];
        let mut answers = Vec::new();
        for frame in &event_loop.outgoing.0 {
            let (first, others) = rest.split_at(frame.left);
            let answer = crate::MessageText::decode_message(first).unwrap();
            let header = answer.masthead();
            let is_refused = header.fixed.value_type == crate::TypeMessage::Error;
            answers.push((header.data_fields.serial_response.unwrap(), is_refused));
            rest = others;
        }
        let expected: Vec<_> = calls.map(|serial| (serial, serial >= 66)).collect();
        assert_eq!(answers, expected);
        check_confirmed(&mut event_loop, &confirmed);
    }

    // Calls that nobody answers leave nothing in the queue, and the next answer goes out as usual.
    #[cfg(target_os = "linux")]
    #[test]
    fn ignored_calls_leave_nothing_to_send() {
        let (mut event_loop, _client, _peer) = event_loop();
        event_loop.methods = Some(super::super::incoming_methods::IncomingMethods::new(
            Answering::default(),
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
