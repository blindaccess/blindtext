//! `EXTERNAL` authentication and file descriptor negotiation, as a pure state machine: it receives
//! bytes and returns what to send.
//!
//! It does not touch sockets. Whoever uses it writes what it leaves in `salida` and passes it what
//! arrives. The deadline is also the caller's: a server that answers garbage forever receives
//! `ERROR` forever, at no memory cost.

use crate::faults::ErrorCable;
use crate::order::OrderBytes;
use crate::output_writer::Writer;

/// The longest line accepted from the server, not counting `\r\n`.
pub const LONG_MAXIMUM_LINE: usize = 4096;
/// The longest GUID stored, in hexadecimal digits.
pub const LONG_MAXIMUM_GUID: usize = 64;
/// Bytes enough for any output: it is the greeting with the longest uid.
pub const LONG_OUTPUT_AUTHENTICATION: usize = 37;

/// The credentials NUL and the start of the greeting.
const GREETING: &[u8] = b"\0AUTH EXTERNAL ";
const END_OF_LINE: &[u8] = b"\r\n";
const BEGIN: &[u8] = b"BEGIN\r\n";
const CANCEL: &[u8] = b"CANCEL\r\n";
const ERROR: &[u8] = b"ERROR\r\n";
const NEGOTIATE_UNIX_FD: &[u8] = b"NEGOTIATE_UNIX_FD\r\n";

/// Decimal digits of a `u32`.
const DIGITS_MAXIMUM_UID: usize = 10;

/// Where the client is in the conversation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateAuthentication {
    /// The greeting has not been sent yet.
    WithoutStart,
    /// `AUTH EXTERNAL` was sent and the `OK` is missing.
    WaitingOk,
    /// `CANCEL` was sent and the `REJECTED` is missing.
    WaitingRejection,
    /// `NEGOTIATE_UNIX_FD` was sent and the reply is missing.
    WaitingAgreementDescriptors,
    /// `BEGIN` was sent: what follows on the socket is already messages.
    Finished {
        /// `true` if the server accepted passing file descriptors.
        descriptors: bool,
    },
    /// The connection must be cut.
    FailedAttempt(ReasonFails),
}

/// Why the connection must be cut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReasonFails {
    /// The server rejected `EXTERNAL`, and there is no other mechanism to try.
    Declined,
    /// Something that does not belong arrived in a state with no way back.
    ResponseUnexpected,
    /// The line has bytes that are not ASCII, or a NUL.
    LineNoAscii,
    /// The line exceeds [`LARGO_MAXIMO_LINEA`].
    LineTooMuchLong,
}

/// Result of one step of the machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    /// Bytes of the input used. What follows was not touched: it may be the first message.
    pub consumed_values: usize,
    /// Bytes left in the output, to send.
    pub written_items: usize,
    pub current_status: StateAuthentication,
}

/// Client of the authentication protocol.
#[derive(Clone, Debug)]
pub struct ClientAuthentication {
    uid: u32,
    negotiate_descriptors: bool,
    current_status: StateAuthentication,
    guid: [u8; LONG_MAXIMUM_GUID],
    long_guid: usize,
}

impl ClientAuthentication {
    /// Client that will present itself as `uid`. `negociar_descriptores` can only be `true` if the
    /// transport passes descriptors: the specification requires it.
    #[must_use]
    pub fn new_item(uid: u32, negotiate_descriptors: bool) -> Self {
        Self {
            uid,
            negotiate_descriptors,
            current_status: StateAuthentication::WithoutStart,
            guid: [0; LONG_MAXIMUM_GUID],
            long_guid: 0,
        }
    }

    #[must_use]
    pub fn current_status(&self) -> StateAuthentication {
        self.current_status
    }

    /// GUID the server sent in the `OK`, in hexadecimal.
    #[must_use]
    pub fn guid(&self) -> Option<&[u8]> {
        self.guid
            .get(..self.long_guid)
            .filter(|guid| !guid.is_empty())
    }

    /// Leaves in `salida` the credentials NUL and `AUTH EXTERNAL` with the uid. It only does
    /// something the first time.
    ///
    /// # Errors
    /// [`ErrorCable::BuferInsuficiente`] if it does not fit. The state does not change and it can
    /// be retried.
    pub fn launch(&mut self, output_result: &mut [u8]) -> Result<Progress, ErrorCable> {
        if self.current_status != StateAuthentication::WithoutStart {
            return Ok(self.without_changes());
        }
        let mut output_writer = Writer::new_item(output_result, OrderBytes::NATIVE);
        output_writer.emit_bytes(GREETING)?;
        write_uid_in_hexadecimal(self.uid, &mut output_writer)?;
        output_writer.emit_bytes(END_OF_LINE)?;
        Ok(self.pass_to(
            StateAuthentication::WaitingOk,
            0,
            output_writer.item_position(),
        ))
    }

    /// Processes at most one line of `entrada`. If the line has not fully arrived, it consumes
    /// nothing: it must be called again with more bytes. The caller repeats while something is
    /// consumed and the conversation has not ended.
    ///
    /// # Errors
    /// [`ErrorCable::BuferInsuficiente`] if the reply does not fit in `salida`. Nothing is consumed
    /// and the state does not change: it can be retried with a buffer of
    /// [`LARGO_SALIDA_AUTENTICACION`] bytes.
    pub fn receive(
        &mut self,
        input_entry: &[u8],
        output_result: &mut [u8],
    ) -> Result<Progress, ErrorCable> {
        if !self.wait_response() {
            return Ok(self.without_changes());
        }
        let Some(end_line) = search_end_of_line(input_entry) else {
            // The line may have come with only the first byte of its end.
            let text_line = input_entry.strip_suffix(b"\r").unwrap_or(input_entry);
            if text_line.len() > LONG_MAXIMUM_LINE {
                return Ok(self.fail_operation(ReasonFails::LineTooMuchLong, 0));
            }
            return Ok(self.without_changes());
        };
        let consumed_values = end_line.saturating_add(END_OF_LINE.len());
        if end_line > LONG_MAXIMUM_LINE {
            return Ok(self.fail_operation(ReasonFails::LineTooMuchLong, consumed_values));
        }
        let text_line = input_entry.get(..end_line).unwrap_or_default();
        if !is_ascii_without_nul(text_line) {
            return Ok(self.fail_operation(ReasonFails::LineNoAscii, consumed_values));
        }
        self.process_line(text_line, consumed_values, output_result)
    }

    fn process_line(
        &mut self,
        text_line: &[u8],
        consumed_values: usize,
        output_result: &mut [u8],
    ) -> Result<Progress, ErrorCable> {
        let (reader_command, argument) = separate_command(text_line);
        match (self.current_status, reader_command) {
            (StateAuthentication::WaitingOk, b"OK") if is_guid(argument) => {
                let (text_line, current_status) = self.after_of_ok();
                let written_items = copy_contents(text_line, output_result)?;
                self.save_guid(argument);
                Ok(self.pass_to(current_status, consumed_values, written_items))
            }
            // There is only one mechanism: a rejection exhausts the list.
            (
                StateAuthentication::WaitingOk | StateAuthentication::WaitingRejection,
                b"REJECTED",
            ) => Ok(self.fail_operation(ReasonFails::Declined, consumed_values)),
            (StateAuthentication::WaitingOk, b"DATA" | b"ERROR") => {
                let written_items = copy_contents(CANCEL, output_result)?;
                Ok(self.pass_to(
                    StateAuthentication::WaitingRejection,
                    consumed_values,
                    written_items,
                ))
            }
            (StateAuthentication::WaitingOk, _) => {
                let written_items = copy_contents(ERROR, output_result)?;
                Ok(self.pass_to(
                    StateAuthentication::WaitingOk,
                    consumed_values,
                    written_items,
                ))
            }
            (StateAuthentication::WaitingAgreementDescriptors, b"AGREE_UNIX_FD") => {
                let written_items = copy_contents(BEGIN, output_result)?;
                let current_status = StateAuthentication::Finished { descriptors: true };
                Ok(self.pass_to(current_status, consumed_values, written_items))
            }
            // An `ERROR` here is not a failure: the connection continues, without descriptors.
            (StateAuthentication::WaitingAgreementDescriptors, b"ERROR") => {
                let written_items = copy_contents(BEGIN, output_result)?;
                let current_status = StateAuthentication::Finished { descriptors: false };
                Ok(self.pass_to(current_status, consumed_values, written_items))
            }
            _ => Ok(self.fail_operation(ReasonFails::ResponseUnexpected, consumed_values)),
        }
    }

    /// What is sent on receiving `OK`, and the state the client is left in.
    fn after_of_ok(&self) -> (&'static [u8], StateAuthentication) {
        if self.negotiate_descriptors {
            (
                NEGOTIATE_UNIX_FD,
                StateAuthentication::WaitingAgreementDescriptors,
            )
        } else {
            (BEGIN, StateAuthentication::Finished { descriptors: false })
        }
    }

    fn wait_response(&self) -> bool {
        matches!(
            self.current_status,
            StateAuthentication::WaitingOk
                | StateAuthentication::WaitingRejection
                | StateAuthentication::WaitingAgreementDescriptors
        )
    }

    fn without_changes(&self) -> Progress {
        Progress {
            consumed_values: 0,
            written_items: 0,
            current_status: self.current_status,
        }
    }

    fn pass_to(
        &mut self,
        current_status: StateAuthentication,
        consumed_values: usize,
        written_items: usize,
    ) -> Progress {
        self.current_status = current_status;
        Progress {
            consumed_values,
            written_items,
            current_status,
        }
    }

    fn fail_operation(&mut self, reason_code: ReasonFails, consumed_values: usize) -> Progress {
        self.pass_to(
            StateAuthentication::FailedAttempt(reason_code),
            consumed_values,
            0,
        )
    }

    fn save_guid(&mut self, guid: &[u8]) {
        if let Some(destination) = self.guid.get_mut(..guid.len()) {
            destination.copy_from_slice(guid);
            self.long_guid = guid.len();
        }
    }
}

/// The identity is the uid in decimal, and it travels in hexadecimal. Since the ASCII digit `n` is
/// `0x3n`, each digit is written as a `3` followed by itself.
fn write_uid_in_hexadecimal(uid: u32, output_writer: &mut Writer<'_>) -> Result<(), ErrorCable> {
    let mut digits = [0_u8; DIGITS_MAXIMUM_UID];
    let mut startup_state = digits.len();
    let mut remainder = uid;
    for digit in digits.iter_mut().rev() {
        *digit = b'0'.saturating_add(u8::try_from(remainder % 10).unwrap_or(0));
        startup_state = startup_state.saturating_sub(1);
        remainder /= 10;
        if remainder == 0 {
            break;
        }
    }
    digits
        .get(startup_state..)
        .unwrap_or_default()
        .iter()
        .try_for_each(|digit| output_writer.emit_bytes(&[b'3', *digit]))
}

fn search_end_of_line(input_entry: &[u8]) -> Option<usize> {
    input_entry
        .windows(END_OF_LINE.len())
        .position(|couple| couple == END_OF_LINE)
}

fn is_ascii_without_nul(text_line: &[u8]) -> bool {
    text_line.is_ascii() && !text_line.contains(&0)
}

/// Splits a line into a command and arguments.
fn separate_command(text_line: &[u8]) -> (&[u8], &[u8]) {
    match text_line.iter().position(|&byte| byte == b' ') {
        Some(space) => {
            let (reader_command, remainder) = text_line.split_at(space);
            (reader_command, remainder.get(1..).unwrap_or_default())
        }
        None => (text_line, &[]),
    }
}

/// The GUID is a single argument in hexadecimal. The specification does not fix its length: its own
/// example uses 12 digits.
fn is_guid(argument: &[u8]) -> bool {
    !argument.is_empty()
        && argument.len() <= LONG_MAXIMUM_GUID
        && argument.iter().all(u8::is_ascii_hexdigit)
}

fn copy_contents(text_line: &[u8], output_result: &mut [u8]) -> Result<usize, ErrorCable> {
    let mut output_writer = Writer::new_item(output_result, OrderBytes::NATIVE);
    output_writer.emit_bytes(text_line)?;
    Ok(output_writer.item_position())
}

#[cfg(test)]
mod test_suite {
    use super::*;
    use core::fmt::Write;
    use proptest::prelude::*;

    type Output = [u8; LONG_OUTPUT_AUTHENTICATION];

    const FINISHED_WITHOUT_DESCRIPTORS: StateAuthentication =
        StateAuthentication::Finished { descriptors: false };

    fn initialized(uid: u32) -> ClientAuthentication {
        started_with(uid, false)
    }

    fn started_with(uid: u32, negotiate: bool) -> ClientAuthentication {
        let mut client = ClientAuthentication::new_item(uid, negotiate);
        let mut output_result: Output = [0; LONG_OUTPUT_AUTHENTICATION];
        client.launch(&mut output_result).unwrap();
        client
    }

    fn greeting_state(uid: u32) -> Vec<u8> {
        let mut output_result: Output = [0; LONG_OUTPUT_AUTHENTICATION];
        let advance = ClientAuthentication::new_item(uid, false)
            .launch(&mut output_result)
            .unwrap();
        assert_eq!(advance.current_status, StateAuthentication::WaitingOk);
        output_result[..advance.written_items].to_vec()
    }

    /// Passes a line and returns the advance and what must be sent.
    fn step(client: &mut ClientAuthentication, input_entry: &[u8]) -> (Progress, Vec<u8>) {
        let mut output_result: Output = [0; LONG_OUTPUT_AUTHENTICATION];
        let advance = client.receive(input_entry, &mut output_result).unwrap();
        (advance, output_result[..advance.written_items].to_vec())
    }

    #[test]
    fn greets_as_in_specification_example() {
        assert_eq!(greeting_state(1000), b"\0AUTH EXTERNAL 31303030\r\n");
    }

    #[test]
    fn uid_is_hex_encoded_from_ascii_digits() {
        assert_eq!(greeting_state(0), b"\0AUTH EXTERNAL 30\r\n");
        assert_eq!(greeting_state(7), b"\0AUTH EXTERNAL 37\r\n");
        assert_eq!(greeting_state(10), b"\0AUTH EXTERNAL 3130\r\n");
        assert_eq!(
            greeting_state(u32::MAX),
            b"\0AUTH EXTERNAL 34323934393637323935\r\n"
        );
        assert_eq!(greeting_state(u32::MAX).len(), LONG_OUTPUT_AUTHENTICATION);
    }

    #[test]
    fn starting_twice_does_not_repeat_greeting() {
        let mut client = initialized(1000);
        let mut output_result: Output = [0; LONG_OUTPUT_AUTHENTICATION];
        assert_eq!(client.launch(&mut output_result).unwrap().written_items, 0);
    }

    #[test]
    fn oversized_hello_can_be_retried() {
        let mut client = ClientAuthentication::new_item(1000, false);
        let mut small_item = [0_u8; 4];
        assert!(matches!(
            client.launch(&mut small_item),
            Err(ErrorCable::BufferInsufficient { .. })
        ));
        assert_eq!(client.current_status(), StateAuthentication::WithoutStart);
        let mut output_result: Output = [0; LONG_OUTPUT_AUTHENTICATION];
        assert_eq!(client.launch(&mut output_result).unwrap().written_items, 25);
    }

    #[test]
    fn specification_example_conversation_is_parsed() {
        let mut client = initialized(1000);
        let (advance, transmit_message) = step(&mut client, b"OK 1234deadbeef\r\n");
        assert_eq!(advance.current_status, FINISHED_WITHOUT_DESCRIPTORS);
        assert_eq!(advance.consumed_values, 17);
        assert_eq!(transmit_message, b"BEGIN\r\n");
        assert_eq!(client.guid(), Some(&b"1234deadbeef"[..]));
    }

    #[test]
    fn accepts_32_digit_guid_from_real_bus() {
        let mut client = initialized(1000);
        let (advance, _) = step(&mut client, b"OK 0123456789abcdef0123456789ABCDEF\r\n");
        assert_eq!(advance.current_status, FINISHED_WITHOUT_DESCRIPTORS);
    }

    #[test]
    fn bytes_after_ok_remain_unconsumed() {
        let mut client = initialized(1000);
        let (advance, _) = step(&mut client, b"OK abcd\r\nl\x01\x00\x01");
        assert_eq!(advance.consumed_values, 9);
    }

    #[test]
    fn split_line_waits_for_more_bytes_without_consuming() {
        let mut client = initialized(1000);
        for input_entry in [&b""[..], b"O", b"OK abcd", b"OK abcd\r"] {
            let (advance, transmit_message) = step(&mut client, input_entry);
            assert_eq!(advance.consumed_values, 0);
            assert_eq!(advance.current_status, StateAuthentication::WaitingOk);
            assert_eq!(transmit_message, b"");
        }
        let (advance, _) = step(&mut client, b"OK abcd\r\n");
        assert_eq!(advance.current_status, FINISHED_WITHOUT_DESCRIPTORS);
    }

    #[test]
    fn rejected_status_exhausts_only_mechanism() {
        let mut client = initialized(1000);
        let (advance, transmit_message) = step(&mut client, b"REJECTED KERBEROS_V4 SKEY\r\n");
        assert_eq!(
            advance.current_status,
            StateAuthentication::FailedAttempt(ReasonFails::Declined)
        );
        assert_eq!(transmit_message, b"");
    }

    #[test]
    fn data_or_error_cancels_and_waits_for_rejection() {
        for text_line in [
            &b"DATA 1234\r\n"[..],
            b"DATA\r\n",
            b"ERROR no sirve\r\n",
            b"ERROR\r\n",
        ] {
            let mut client = initialized(1000);
            let (advance, transmit_message) = step(&mut client, text_line);
            assert_eq!(
                advance.current_status,
                StateAuthentication::WaitingRejection
            );
            assert_eq!(transmit_message, b"CANCEL\r\n");
            let (advance, _) = step(&mut client, b"REJECTED EXTERNAL\r\n");
            assert_eq!(
                advance.current_status,
                StateAuthentication::FailedAttempt(ReasonFails::Declined)
            );
        }
    }

    #[test]
    fn any_message_while_awaiting_rejection_closes_connection() {
        for text_line in [&b"OK abcd\r\n"[..], b"DATA\r\n", b"ERROR\r\n", b"X\r\n"] {
            let mut client = initialized(1000);
            step(&mut client, b"DATA\r\n");
            let (advance, transmit_message) = step(&mut client, text_line);
            assert_eq!(
                advance.current_status,
                StateAuthentication::FailedAttempt(ReasonFails::ResponseUnexpected)
            );
            assert_eq!(transmit_message, b"");
        }
    }

    #[test]
    fn unknown_command_gets_error_and_connection_keeps_waiting() {
        let mut client = initialized(1000);
        for text_line in [
            &b"FOOBAR\r\n"[..],
            b"EXTENSION_COM_MI_COSA x\r\n",
            b"\r\n",
            b"ok abcd\r\n",
            b"AGREE_UNIX_FD\r\n",
        ] {
            let (advance, transmit_message) = step(&mut client, text_line);
            assert_eq!(advance.current_status, StateAuthentication::WaitingOk);
            assert_eq!(transmit_message, b"ERROR\r\n");
        }
        let (advance, _) = step(&mut client, b"OK abcd\r\n");
        assert_eq!(advance.current_status, FINISHED_WITHOUT_DESCRIPTORS);
    }

    #[test]
    fn invalid_guid_ok_is_treated_as_other_message() {
        let length = format!("OK {}\r\n", "a".repeat(LONG_MAXIMUM_GUID + 1));
        for text_line in [
            &b"OK\r\n"[..],
            b"OK \r\n",
            b"OK xyz\r\n",
            b"OK ab cd\r\n",
            length.as_bytes(),
        ] {
            let mut client = initialized(1000);
            let (advance, transmit_message) = step(&mut client, text_line);
            assert_eq!(advance.current_status, StateAuthentication::WaitingOk);
            assert_eq!(transmit_message, b"ERROR\r\n");
            assert_eq!(client.guid(), None);
        }
    }

    #[test]
    fn nonascii_bytes_or_nul_terminate_connection() {
        for text_line in [&b"OK \xffabcd\r\n"[..], b"OK \0abcd\r\n", b"\0\r\n"] {
            let mut client = initialized(1000);
            let (advance, _) = step(&mut client, text_line);
            assert_eq!(
                advance.current_status,
                StateAuthentication::FailedAttempt(ReasonFails::LineNoAscii)
            );
        }
    }

    #[test]
    fn endless_line_closes_connection() {
        let mut client = initialized(1000);
        let garbage = vec![b'A'; LONG_MAXIMUM_LINE + 1];
        let (advance, _) = step(&mut client, &garbage);
        assert_eq!(
            advance.current_status,
            StateAuthentication::FailedAttempt(ReasonFails::LineTooMuchLong)
        );

        let mut client = initialized(1000);
        let mut with_end = vec![b'A'; LONG_MAXIMUM_LINE + 1];
        with_end.extend_from_slice(b"\r\n");
        let (advance, _) = step(&mut client, &with_end);
        assert_eq!(
            advance.current_status,
            StateAuthentication::FailedAttempt(ReasonFails::LineTooMuchLong)
        );

        let mut client = initialized(1000);
        let mut fair = vec![b'A'; LONG_MAXIMUM_LINE];
        fair.extend_from_slice(b"\r\n");
        let (advance, _) = step(&mut client, &fair);
        assert_eq!(advance.current_status, StateAuthentication::WaitingOk);
    }

    // The longest refusal of the descriptors is the same one when its end comes in two parts.
    #[test]
    fn a_line_end_in_two_parts_does_not_close_the_connection() {
        let mut line = b"ERROR ".to_vec();
        line.resize(LONG_MAXIMUM_LINE, b'x');
        let whole = [&line[..], b"\r\n"].concat();
        for first in [line.len(), line.len() + 1, whole.len()] {
            let mut client = started_with(1000, true);
            step(&mut client, b"OK abcd\r\n");
            let (advance, _) = step(&mut client, &whole[..first]);
            assert_eq!(advance.consumed_values == whole.len(), first == whole.len());
            let (_, written) = step(&mut client, &whole);
            assert_eq!(client.current_status(), FINISHED_WITHOUT_DESCRIPTORS);
            assert!(first == whole.len() || written == BEGIN);
        }
    }

    #[test]
    fn oversized_response_is_not_consumed_or_stateful() {
        let mut client = initialized(1000);
        let mut small_item = [0_u8; 2];
        assert!(matches!(
            client.receive(b"OK abcd\r\n", &mut small_item),
            Err(ErrorCable::BufferInsufficient { .. })
        ));
        assert_eq!(client.current_status(), StateAuthentication::WaitingOk);
        assert_eq!(client.guid(), None);
        let (advance, _) = step(&mut client, b"OK abcd\r\n");
        assert_eq!(advance.current_status, FINISHED_WITHOUT_DESCRIPTORS);
    }

    #[test]
    fn finished_or_failed_operation_consumes_nothing() {
        let mut client = initialized(1000);
        step(&mut client, b"OK abcd\r\n");
        let (advance, transmit_message) = step(&mut client, b"OK otra\r\n");
        assert_eq!(advance.consumed_values, 0);
        assert_eq!(transmit_message, b"");
        assert_eq!(client.guid(), Some(&b"abcd"[..]));

        let mut client = initialized(1000);
        step(&mut client, b"REJECTED\r\n");
        assert_eq!(step(&mut client, b"OK abcd\r\n").0.consumed_values, 0);
    }

    #[test]
    fn does_not_process_input_before_start() {
        let mut client = ClientAuthentication::new_item(1000, false);
        let (advance, _) = step(&mut client, b"OK abcd\r\n");
        assert_eq!(advance.consumed_values, 0);
        assert_eq!(advance.current_status, StateAuthentication::WithoutStart);
    }

    #[test]
    fn accepts_specification_example_negotiation() {
        let mut client = started_with(1000, true);
        let (advance, transmit_message) = step(&mut client, b"OK 1234deadbeef\r\n");
        assert_eq!(
            advance.current_status,
            StateAuthentication::WaitingAgreementDescriptors
        );
        assert_eq!(transmit_message, b"NEGOTIATE_UNIX_FD\r\n");
        assert_eq!(client.guid(), Some(&b"1234deadbeef"[..]));
        let (advance, transmit_message) = step(&mut client, b"AGREE_UNIX_FD\r\n");
        assert_eq!(
            advance.current_status,
            StateAuthentication::Finished { descriptors: true }
        );
        assert_eq!(transmit_message, b"BEGIN\r\n");
    }

    #[test]
    fn negotiation_error_is_not_an_authentication_failure() {
        for text_line in [&b"ERROR Not supported on this OS\r\n"[..], b"ERROR\r\n"] {
            let mut client = started_with(1000, true);
            step(&mut client, b"OK 1234deadbeef\r\n");
            let (advance, transmit_message) = step(&mut client, text_line);
            assert_eq!(advance.current_status, FINISHED_WITHOUT_DESCRIPTORS);
            assert_eq!(transmit_message, b"BEGIN\r\n");
        }
    }

    #[test]
    fn no_descriptor_request_means_no_negotiation() {
        let mut client = started_with(1000, false);
        let (advance, transmit_message) = step(&mut client, b"OK abcd\r\n");
        assert_eq!(advance.current_status, FINISHED_WITHOUT_DESCRIPTORS);
        assert_eq!(transmit_message, b"BEGIN\r\n");
    }

    #[test]
    fn unexpected_negotiation_message_closes_connection() {
        for text_line in [
            &b"OK abcd\r\n"[..],
            b"REJECTED\r\n",
            b"DATA\r\n",
            b"RARO\r\n",
            b"\r\n",
        ] {
            let mut client = started_with(1000, true);
            step(&mut client, b"OK abcd\r\n");
            let (advance, transmit_message) = step(&mut client, text_line);
            assert_eq!(
                advance.current_status,
                StateAuthentication::FailedAttempt(ReasonFails::ResponseUnexpected)
            );
            assert_eq!(transmit_message, b"");
        }
    }

    #[test]
    fn agreement_before_ok_is_not_valid() {
        let mut client = started_with(1000, true);
        let (advance, transmit_message) = step(&mut client, b"AGREE_UNIX_FD\r\n");
        assert_eq!(advance.current_status, StateAuthentication::WaitingOk);
        assert_eq!(transmit_message, b"ERROR\r\n");
    }

    #[test]
    fn bytes_after_agreement_remain_unconsumed() {
        let mut client = started_with(1000, true);
        step(&mut client, b"OK abcd\r\n");
        let (advance, _) = step(&mut client, b"AGREE_UNIX_FD\r\nl\x01\x00\x01");
        assert_eq!(advance.consumed_values, 15);
    }

    #[test]
    fn output_overflow_agreement_can_be_retried() {
        let mut client = started_with(1000, true);
        step(&mut client, b"OK abcd\r\n");
        let mut small_item = [0_u8; 2];
        assert!(
            client
                .receive(b"AGREE_UNIX_FD\r\n", &mut small_item)
                .is_err()
        );
        assert_eq!(
            client.current_status(),
            StateAuthentication::WaitingAgreementDescriptors
        );
        let (advance, _) = step(&mut client, b"AGREE_UNIX_FD\r\n");
        assert_eq!(
            advance.current_status,
            StateAuthentication::Finished { descriptors: true }
        );
    }

    /// Runs the whole machine over an input, split into chunks of the requested length.
    fn run_command(
        input_entry: &[u8],
        audio_chunk: usize,
        negotiate: bool,
    ) -> (StateAuthentication, Vec<u8>) {
        let mut client = started_with(1000, negotiate);
        let mut delivered_message = Vec::new();
        let mut delivered_value = 0;
        let mut available_item = 0;
        while available_item < input_entry.len() {
            available_item = (available_item + audio_chunk).min(input_entry.len());
            loop {
                let (advance, output_result) =
                    step(&mut client, &input_entry[delivered_value..available_item]);
                delivered_message.extend_from_slice(&output_result);
                delivered_value += advance.consumed_values;
                if advance.consumed_values == 0 {
                    break;
                }
            }
        }
        (client.current_status(), delivered_message)
    }

    proptest! {
        #[test]
        fn bytes_to_the_random_never_break(input_entry in prop::collection::vec(any::<u8>(), 0..256)) {
            let mut client = initialized(1000);
            let mut remaining = &input_entry[..];
            loop {
                let (advance, _) = step(&mut client, remaining);
                prop_assert!(advance.consumed_values <= remaining.len());
                if advance.consumed_values == 0 {
                    break;
                }
                remaining = &remaining[advance.consumed_values..];
            }
        }

        #[test]
        fn any_uid_greets_with_their_digits(uid in any::<u32>()) {
            let mut hexadecimal = String::new();
            for digit in uid.to_string().bytes() {
                write!(hexadecimal, "{digit:02x}").unwrap();
            }
            prop_assert_eq!(
                greeting_state(uid),
                format!("\0AUTH EXTERNAL {hexadecimal}\r\n").into_bytes()
            );
        }

        #[test]
        fn split_the_input_no_changes_the_result(
            line_count in prop::collection::vec(
                prop::sample::select(vec![
                    &b"OK abcd\r\n"[..],
                    b"REJECTED\r\n",
                    b"DATA\r\n",
                    b"ERROR\r\n",
                    b"RARO\r\n",
                    b"AGREE_UNIX_FD\r\n",
                ]),
                0..6,
            ),
            audio_chunk in 1_usize..12,
            negotiate in any::<bool>(),
        ) {
            let input_entry = line_count.concat();
            prop_assert_eq!(
                run_command(&input_entry, audio_chunk, negotiate),
                run_command(&input_entry, input_entry.len().max(1), negotiate)
            );
        }
    }
}
