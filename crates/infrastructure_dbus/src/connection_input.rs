//! Reads messages from a unix connection, with the descriptors that accompany them.
//!
//! Each read is a `recvmsg` that writes directly into the free queue of the [`Reception`] and
//! collects the `SCM_RIGHTS` descriptors into a fixed queue, without allocating memory. When a
//! message is delivered, its header's `UNIX_FDS` field is checked against the received descriptors:
//! the message claims the first `UNIX_FDS` of the queue, in order.
//!
//! If the kernel or the limits force closing descriptors (more than 64 in one read, or the queue
//! full), the bytes are kept and the stream stays synchronized: only the message that carried them
//! is discarded, and it is reported with [`ErrorInput::DescriptorsLost`].

use std::io;
use std::os::fd::OwnedFd;

use ffi_linux::ErrorReception as ErrorDescriptors;
use thiserror::Error;

use crate::connection::ConnectionUnix;
use crate::faults::ErrorCable;
use crate::masthead::{Header, MessageText};
use crate::reception::{ErrorReception, Reception};
use crate::request_table::classify_header;
use crate::unreadable_header::{Remains, remains_of};
use descriptors::QueueDescriptors;

mod descriptors;

/// Errors when reading messages or claiming their descriptors.
#[derive(Debug, Error)]
pub enum ErrorInput {
    #[error("falló la lectura del socket unix: {0}")]
    Platform(#[source] io::Error),
    #[error("el socket truncó los datos recibidos")]
    DataTruncated,
    #[error("el búfer de recepción está lleno: hay que consumir mensajes antes de leer")]
    BufferFull,
    #[error(transparent)]
    Cable(#[from] ErrorCable),
    #[error(transparent)]
    Reception(#[from] ErrorReception),
    /// Descriptors were lost and the message that carried them was discarded. The stream stays in
    /// sync: reading can continue. All other errors force cutting the connection.
    #[error("se perdieron descriptores y se descartó el mensaje que los traía")]
    DescriptorsLost,
    /// The frame was complete and its body could not be read, so only that message was left out.
    #[error("se descartó un mensaje completo que no se puede leer")]
    MessageUnreadable,
    #[error("el mensaje declara {declared} descriptores y no se negociaron")]
    DescriptorsWithoutNegotiate { declared: u32 },
    #[error("el mensaje declara {declared} descriptores y solo se recibieron {incoming}")]
    DescriptorsMissing { declared: u32, incoming: usize },
    #[error("llegaron {remaining_excess} descriptores que ningún mensaje declaró")]
    DescriptorsLeftovers { remaining_excess: usize },
    #[error(
        "el mensaje declara {declared} descriptores y la salida tiene {available_items} libres"
    )]
    OutputInsufficient {
        declared: u32,
        available_items: usize,
    },
}

impl ErrorInput {
    /// `true` if the stream remains synchronized and reading can continue after this error.
    #[must_use]
    pub const fn only_discard_a_message(&self) -> bool {
        matches!(self, Self::DescriptorsLost | Self::MessageUnreadable)
    }
}

/// Result of a socket read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reading {
    /// Bytes arrived, already confirmed in the reception.
    Bytes(usize),
    /// The socket has no data now: wait for readability.
    WithoutData,
    /// The other end closed the connection.
    ClosedState,
}

/// A complete message, with the descriptors that it declares.
enum Opened<'a> {
    Readable(MessageText<'a>, u32),
    /// With the request that it answers, if that can be read.
    Unreadable(u32, Option<u32>),
}

// The request that a message answers.
fn answered_by(header: &Header<'_>) -> Option<u32> {
    classify_header(header).map(|(serial, _)| serial)
}

// Separate a message that only has to be left out from a stream that cannot be followed.
fn open_message(bytes: &[u8]) -> Result<Opened<'_>, ErrorInput> {
    let correspondence = match MessageText::decode_message(bytes) {
        Ok(correspondence) => correspondence,
        // The daemon starts the count of nested lists again in each structure, so it forwards
        // signatures that are too deep here. Its descriptors go away with it, and no others.
        Err(ErrorCable::DepthListsExceeded) => {
            let remains = remains_of(bytes)?;
            return Ok(Opened::Unreadable(remains.descriptors, remains.answered));
        }
        Err(error) => return Err(error.into()),
    };
    let data_fields = &correspondence.masthead().data_fields;
    data_fields.validate_names()?;
    let declared = data_fields.amount_descriptors();
    Ok(if correspondence.validate_input().is_ok() {
        Opened::Readable(correspondence, declared)
    } else {
        Opened::Unreadable(declared, answered_by(correspondence.masthead()))
    })
}

// Pass the header of a message that does not fit to whoever asks, and tell what is left to know of it.
fn read_exceeded<R>(
    header_state: &[u8],
    execute_processing: impl FnOnce(Option<&Header<'_>>) -> R,
) -> Result<(R, Remains), ErrorInput> {
    match Header::decode_message(header_state) {
        Ok(masthead) => {
            masthead.data_fields.validate_names()?;
            let remains = Remains {
                descriptors: masthead.data_fields.amount_descriptors(),
                answered: None,
            };
            Ok((execute_processing(Some(&masthead)), remains))
        }
        // the same signature that is left out when the message fits
        Err(ErrorCable::DepthListsExceeded) => {
            let remains = remains_of(header_state)?;
            Ok((execute_processing(None), remains))
        }
        Err(error) => Err(error.into()),
    }
}

/// Message reception for a connection, with its descriptor queue.
pub struct InputConnection<'a> {
    reception: Reception<'a>,
    descriptors: QueueDescriptors,
    negotiated: bool,
    /// The request whose answer was in the last message that was left out.
    unanswered: Option<u32>,
}

impl<'a> InputConnection<'a> {
    /// Takes a reception, which may carry the bytes left over from authentication.
    /// `descriptors_negotiated` is the result of `authenticate_connection`: without it, a message that
    /// declares descriptors is a violation.
    #[must_use]
    pub fn new(reception: Reception<'a>, descriptors_negotiated: bool) -> Self {
        Self {
            reception,
            descriptors: QueueDescriptors::new(),
            negotiated: descriptors_negotiated,
            unanswered: None,
        }
    }

    /// The request whose answer was discarded, once, after an error that only discards a message. No
    /// other answer to it will come.
    pub const fn take_unanswered(&mut self) -> Option<u32> {
        self.unanswered.take()
    }

    /// Bytes received and not yet delivered.
    #[must_use]
    pub const fn long_accumulated(&self) -> usize {
        self.reception.long_accumulated()
    }

    /// Bytes received and not yet delivered, exactly as they arrived.
    #[must_use]
    pub fn bytes_pending(&self) -> &[u8] {
        self.reception.bytes_pending()
    }

    /// Whether authentication negotiated passing descriptors.
    #[must_use]
    pub const fn descriptors_negotiated(&self) -> bool {
        self.negotiated
    }

    /// Does a single read with `recvmsg` directly into the free queue of the buffer.
    ///
    /// Does not read more than needed: it requests at most what fits. With the buffer full it fails
    /// with `BufferFull`, because an empty buffer would make the socket answer zero, as if it had
    /// closed.
    ///
    /// # Errors
    /// Socket errors, fixed header errors, or `BufferFull`. `EAGAIN` is not an error: it is
    /// [`Reading::WithoutData`], and `EINTR` is retried.
    pub fn read_from(&mut self, connection: &ConnectionUnix) -> Result<Reading, ErrorInput> {
        let free = self.reception.space_free();
        // without its place, a loss could take the descriptors of another message
        if free.is_empty() || !self.descriptors.has_room_for_loss() {
            return Err(ErrorInput::BufferFull);
        }
        let outcome = loop {
            match ffi_linux::receive_descriptors(
                connection.as_fd(),
                free,
                &mut self.descriptors.slots,
            ) {
                Ok(outcome) => break outcome,
                Err(ErrorDescriptors::Platform(errno)) => {
                    let error = io::Error::from_raw_os_error(errno.raw_os_error());
                    match error.kind() {
                        io::ErrorKind::WouldBlock => return Ok(Reading::WithoutData),
                        io::ErrorKind::Interrupted => {}
                        _ => return Err(ErrorInput::Platform(error)),
                    }
                }
                Err(ErrorDescriptors::DataTruncated) => return Err(ErrorInput::DataTruncated),
            }
        };
        self.descriptors
            .register_entry(outcome.descriptors, outcome.descriptors_lost);
        if outcome.bytes == 0 {
            return Ok(Reading::ClosedState);
        }
        self.reception.confirm(outcome.bytes)?;
        Ok(Reading::Bytes(outcome.bytes))
    }

    // Skip a first message whose header never fits, and tell whether there was one.
    fn skip_endless(&mut self) -> Result<bool, ErrorInput> {
        let is_endless = self.reception.has_endless_header()?;
        if is_endless {
            // nobody can tell whether the descriptors that wait are of this message
            self.descriptors.require_without_leftovers(0)?;
            self.reception.discard_exceeded()?;
        }
        Ok(is_endless)
    }

    /// If the first message is larger than the whole reception buffer and its header has already
    /// arrived, it passes that header to `execute_processing`, discards the descriptors it carries, and skips
    /// the message: bytes that have already arrived are forgotten, and those still missing are read
    /// and thrown away without being stored or allocating memory. The connection stays synchronized
    /// for the next message. Returns `None` if the first message fits or if part of its header is
    /// missing. A header that is itself larger than the buffer never arrives whole, so nobody can
    /// tell whose the message was, and `execute_processing` receives nothing.
    ///
    /// # Errors
    /// Header or descriptor errors, which force cutting the connection. Descriptors that may be of a
    /// message without a readable header cannot be given to anyone.
    pub fn skip_first_exceeded<R>(
        &mut self,
        execute_processing: impl FnOnce(Option<&Header<'_>>) -> R,
    ) -> Result<Option<R>, ErrorInput> {
        if self.skip_endless()? {
            return Ok(Some(execute_processing(None)));
        }
        let Some((_, header_state)) = self.reception.first_exceeded()? else {
            return Ok(None);
        };
        let (outcome, remains) = read_exceeded(header_state, execute_processing)?;
        // whoever asked did not see the header, so the request that it answers is told apart
        self.unanswered = remains.answered;
        self.descriptors
            .drop_claimed(remains.descriptors, self.negotiated)?;
        self.reception.discard_exceeded()?;
        self.descriptors
            .require_without_leftovers(self.reception.long_accumulated())?;
        Ok(Some(outcome))
    }

    /// Delivers the first complete message to `execute_processing`, together with its descriptors in
    /// `output_result`, and consumes it. Returns `None` if there is not yet a complete message.
    ///
    /// The message claims the first `UNIX_FDS` descriptors of the queue. `output_result` needs at least
    /// that many empty slots, and `execute_processing` becomes their owner on return.
    ///
    /// # Errors
    /// `DescriptorsLost` if the message carried descriptors that were closed, and
    /// `MessageUnreadable` if its body cannot be read: that message was discarded and reading can
    /// continue. Any other error is a protocol violation and the message stays unconsumed, so the
    /// connection must be cut.
    pub fn with_first_message<R>(
        &mut self,
        output_result: &mut [Option<OwnedFd>],
        execute_processing: impl FnOnce(&MessageText<'_>) -> R,
    ) -> Result<Option<R>, ErrorInput> {
        let Some(bytes) = self.reception.first_message()? else {
            return Ok(None);
        };
        self.unanswered = None;
        let (correspondence, declared) = match open_message(bytes)? {
            Opened::Readable(correspondence, declared) => (correspondence, declared),
            Opened::Unreadable(declared, answered) => {
                self.unanswered = answered;
                self.descriptors.drop_claimed(declared, self.negotiated)?;
                return self.leave_out_first();
            }
        };
        let claim_notice = self
            .descriptors
            .claim(declared, self.negotiated, output_result);
        let outcome = match claim_notice {
            Ok(()) => Some(execute_processing(&correspondence)),
            // The bytes were valid: only this message is discarded, so as not to lose the thread.
            Err(ErrorInput::DescriptorsLost) => {
                self.unanswered = answered_by(correspondence.masthead());
                None
            }
            Err(error) => return Err(error),
        };
        self.reception.consume_first_message()?;
        self.descriptors
            .require_without_leftovers(self.reception.long_accumulated())?;
        outcome.map_or(Err(ErrorInput::DescriptorsLost), |r| Ok(Some(r)))
    }

    // Consume a message that cannot be read. Its length is known, so the next one is in its place.
    fn leave_out_first<R>(&mut self) -> Result<Option<R>, ErrorInput> {
        self.reception.consume_first_message()?;
        self.descriptors
            .require_without_leftovers(self.reception.long_accumulated())?;
        Err(ErrorInput::MessageUnreadable)
    }
}

#[cfg(test)]
mod test_suite {
    use std::error::Error;
    use std::fs::File;
    use std::io::{Read, Write};
    use std::os::fd::{AsFd, OwnedFd};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::time::{Duration, Instant};

    use ffi_linux::send_with_descriptors;

    use super::{ErrorInput, InputConnection, Reading};
    use crate::connection::ConnectionUnix;
    use crate::direction_value::unix_path_address;
    use crate::masthead::MessageText;
    use crate::masthead::{DataFields, Flags, TypeMessage};
    use crate::order::OrderBytes;
    use crate::outgoing_message::WriterMessage;
    use crate::reception::Reception;
    use crate::signature::MethodSignature;

    /// One production end and the other end, for testing.
    fn couple() -> Result<(ConnectionUnix, UnixStream), Box<dyn Error>> {
        let folder = tempfile::tempdir()?;
        let socket_path = folder.path().join("input.sock");
        let server = UnixListener::bind(&socket_path)?;
        let direction_value = unix_path_address(&socket_path);
        let mut connection = ConnectionUnix::establish_connection(
            &direction_value,
            Instant::now() + Duration::from_secs(1),
        )?;
        let (peer, _) = server.accept()?;
        assert!(connection.confirm_connection()?);
        Ok((connection, peer))
    }

    /// Method call without a reply that declares `descriptors` and carries `indices` as `h`.
    fn correspondence(serial: u32, descriptors: Option<u32>, indices: &[u32]) -> Vec<u8> {
        let mut buffer_data = [0_u8; 512];
        let signature = "h".repeat(indices.len());
        let mut data_fields = DataFields::call_method(
            Some("org.blindtext.Destination"),
            crate::string::DirectoryPath::new(b"/org/blindtext").unwrap(),
            "org.blindtext.Interface",
            "Pasar",
            MethodSignature::new(signature.as_bytes()).unwrap(),
        );
        data_fields.descriptors = descriptors;
        let mut output_writer = WriterMessage::new(
            &mut buffer_data,
            OrderBytes::Small,
            (TypeMessage::CallMethod, Flags::WITHOUT_RESPONSE),
            serial,
            &data_fields,
        )
        .unwrap();
        for item_index in indices {
            output_writer
                .message_body()
                .write_descriptor(*item_index)
                .unwrap();
        }
        output_writer.complete().unwrap().to_vec()
    }

    /// A pipe: what is written to the write end is read through the received descriptor.
    fn pipe() -> (std::io::PipeReader, std::io::PipeWriter) {
        std::io::pipe().unwrap()
    }

    /// Reads until the writers are gone, but not for ever: one that is still open is a leak.
    fn read_whole(
        reader: &mut std::io::PipeReader,
        text: &mut String,
    ) -> Result<(), Box<dyn Error>> {
        let limit = Instant::now() + Duration::from_secs(5);
        let mut bytes = Vec::new();
        loop {
            ffi_linux::wait_socket(&*reader, ffi_linux::InterestSocket::Reading, limit)?;
            let mut part = [0_u8; 256];
            let count = reader.read(&mut part)?;
            if count == 0 {
                text.push_str(std::str::from_utf8(&bytes)?);
                return Ok(());
            }
            bytes.extend_from_slice(&part[..count]);
        }
    }

    // A message that cannot be read goes away with its own descriptors, and the next one keeps its.
    #[test]
    fn an_unreadable_signature_takes_no_other_descriptor() -> Result<(), Box<dyn Error>> {
        let mut unreadable = correspondence(1, None, &[0]);
        // 33 lists one inside another fit in the place of a name
        let deep = [b"a".repeat(33), b"y".to_vec()].concat();
        unreadable = with_deep_signature(&unreadable, &deep);
        for joined in [true, false] {
            assert_eq!(text_after(&unreadable, joined)?, "own");
        }
        Ok(())
    }

    // Send a message that cannot be read, and give what arrives by the descriptor of the next one.
    fn text_after(unreadable: &[u8], joined: bool) -> Result<String, Box<dyn Error>> {
        let (connection, peer) = couple()?;
        let (mut reader, writer) = pipe();
        let next = correspondence(2, Some(1), &[0]);
        if joined {
            send_with_descriptors(&peer, &[unreadable, &next].concat(), &[writer.as_fd()])?;
        } else {
            send_with_descriptors(&peer, unreadable, &[])?;
            send_with_descriptors(&peer, &next, &[writer.as_fd()])?;
        }
        drop(writer);
        let mut storage = [0_u8; 1024];
        let mut input = InputConnection::new(Reception::new(&mut storage), true);
        let mut output: [Option<OwnedFd>; 1] = [None];
        let left_out = following(&mut input, &connection, &mut output, |_| ());
        assert!(left_out.is_err_and(|error| error.only_discard_a_message()));
        let serial = |message: &crate::masthead::MessageText<'_>| message.masthead().fixed.serial;
        assert_eq!(following(&mut input, &connection, &mut output, serial)?, 2);
        let mut file = File::from(output[0].take().ok_or("the descriptor is gone")?);
        file.write_all(b"own")?;
        drop(file);
        let mut text = String::new();
        read_whole(&mut reader, &mut text)?;
        Ok(text)
    }

    /// The same message, whose body has another signature.
    fn with_deep_signature(message: &[u8], signature: &[u8]) -> Vec<u8> {
        let start = message
            .windows(6)
            .position(|bytes| bytes == b"\x08\x01g\0\x01h");
        let start = start.expect("the field of the signature");
        let fields = u32::from_le_bytes(message[12..16].try_into().unwrap());
        let mut fields = message[16..16 + usize::try_from(fields).unwrap()].to_vec();
        let place = start - 16;
        let mut field = b"\x08\x01g\0".to_vec();
        field.push(u8::try_from(signature.len()).unwrap());
        field.extend_from_slice(signature);
        field.push(0);
        // the fields after it go before, and each one starts at a multiple of eight
        let after = (place + 7).next_multiple_of(8).min(fields.len());
        let rest = fields.split_off(after);
        fields.truncate(place);
        fields.extend(rest);
        fields.resize(fields.len().next_multiple_of(8), 0);
        fields.extend_from_slice(&field);
        let mut changed = message[..12].to_vec();
        changed.extend_from_slice(&u32::try_from(fields.len()).unwrap().to_le_bytes());
        changed.extend_from_slice(&fields);
        while !changed.len().is_multiple_of(8) {
            changed.push(0);
        }
        changed.extend_from_slice(&message[message.len() - 4..]);
        changed
    }

    // The signature of an answer cannot be read, and the request that it answers still ends, whether the
    // message fits or not.
    #[test]
    fn an_answer_with_a_deep_signature_tells_its_request() -> Result<(), Box<dyn Error>> {
        let deep = [b"a".repeat(33), b"y".to_vec()].concat();
        for body in [4_u32, 5000] {
            let mut answer = with_deep_signature(&answer_to(77), &deep);
            answer.truncate(answer.len() - 4);
            answer[4..8].copy_from_slice(&body.to_le_bytes());
            answer.extend(vec![0; usize::try_from(body)?]);
            let (connection, peer) = couple()?;
            // the answer declares a descriptor, which goes away with it
            let (_reader, writer) = pipe();
            send_with_descriptors(&peer, &answer, &[writer.as_fd()])?;
            let mut storage = [0_u8; 1024];
            let mut input = InputConnection::new(Reception::new(&mut storage), true);
            assert!(matches!(input.read_from(&connection)?, Reading::Bytes(_)));
            let fits = input.with_first_message(&mut [], |_| ());
            if body == 4 {
                assert!(fits.is_err_and(|error| error.only_discard_a_message()));
            } else {
                assert!(fits?.is_none());
                assert!(input.skip_first_exceeded(|_| ())?.is_some());
            }
            assert_eq!(input.take_unanswered(), Some(77), "{body}");
        }
        Ok(())
    }

    // The answer to a request, with one number.
    fn answer_to(serial: u32) -> Vec<u8> {
        use crate::masthead::{DataFields, Flags};
        let mut bytes = [0_u8; 256];
        let fields = DataFields {
            serial_response: Some(serial),
            signature: Some(crate::MethodSignature::new(b"h").unwrap()),
            descriptors: Some(1),
            ..DataFields::default()
        };
        let kind = (crate::TypeMessage::ReturnMethod, Flags::default());
        let order = crate::OrderBytes::Small;
        let mut message = crate::WriterMessage::new(&mut bytes, order, kind, 9, &fields).unwrap();
        message.message_body().write_u32(0).unwrap();
        message.complete().unwrap().to_vec()
    }

    // A signature that is too deep is left out also when its message is larger than the buffer.
    #[test]
    fn a_large_message_with_a_deep_signature_is_skipped() -> Result<(), Box<dyn Error>> {
        let deep = [b"a".repeat(33), b"y".to_vec()].concat();
        let mut large = with_deep_signature(&correspondence(1, None, &[0]), &deep);
        let body = 5000_u32;
        large.truncate(large.len() - 4);
        large[4..8].copy_from_slice(&body.to_le_bytes());
        large.extend(vec![0; usize::try_from(body)?]);
        let (connection, mut peer) = couple()?;
        peer.write_all(&large)?;
        peer.write_all(&correspondence(2, None, &[]))?;
        let mut storage = [0_u8; 1024];
        let mut input = InputConnection::new(Reception::new(&mut storage), true);
        assert!(matches!(input.read_from(&connection)?, Reading::Bytes(_)));
        assert!(input.with_first_message(&mut [], |_| ())?.is_none());
        let is_unknown = input.skip_first_exceeded(|header| header.is_none())?;
        assert_eq!(is_unknown, Some(true));
        // it was a call, so nobody waits for it
        assert_eq!(input.take_unanswered(), None);
        let serial = |message: &crate::masthead::MessageText<'_>| message.masthead().fixed.serial;
        assert_eq!(following(&mut input, &connection, &mut [], serial)?, 2);
        Ok(())
    }

    // The answer lost its descriptors, and whoever asked can be told.
    #[test]
    fn an_answer_that_is_left_out_names_its_request() -> Result<(), Box<dyn Error>> {
        let (connection, peer) = couple()?;
        let (_reader, writer) = pipe();
        let carried: Vec<_> = (0..70).map(|_| writer.as_fd()).collect();
        let fields = DataFields {
            serial_response: Some(9),
            descriptors: Some(70),
            ..DataFields::default()
        };
        let mut buffer = [0_u8; 256];
        let kind = (TypeMessage::ReturnMethod, Flags::default());
        let answer = WriterMessage::new(&mut buffer, OrderBytes::Small, kind, 1, &fields)?;
        send_with_descriptors(&peer, answer.complete()?, &carried)?;
        send_with_descriptors(&peer, &correspondence(2, Some(70), &[]), &carried)?;
        let mut storage = [0_u8; 1024];
        let mut input = InputConnection::new(Reception::new(&mut storage), true);
        for expected in [Some(9), None] {
            let lost = following(&mut input, &connection, &mut [], |_| ());
            assert!(matches!(lost, Err(ErrorInput::DescriptorsLost)));
            assert_eq!(input.take_unanswered(), expected);
        }
        Ok(())
    }

    // A header larger than the buffer is skipped, and the small messages around it arrive.
    #[test]
    fn an_endless_header_loses_no_other_message() -> Result<(), Box<dyn Error>> {
        let (connection, mut peer) = couple()?;
        let small = |serial| correspondence(serial, None, &[]);
        let path = format!("/{}", "a".repeat(5000));
        let mut large = vec![0_u8; 8192];
        let fields = DataFields::event_signal(
            crate::string::DirectoryPath::new(path.as_bytes())?,
            "org.blindtext.Interface",
            "Pasar",
            MethodSignature::EMPTIES,
        );
        let writer = WriterMessage::event_signal(&mut large, OrderBytes::Small, 2, &fields)?;
        let large = writer.complete()?.to_vec();
        peer.write_all(&[small(1), large[..16].to_vec()].concat())?;
        let mut storage = [0_u8; 1024];
        let mut input = InputConnection::new(Reception::new(&mut storage), true);
        let serial = |message: &crate::masthead::MessageText<'_>| message.masthead().fixed.serial;
        assert_eq!(following(&mut input, &connection, &mut [], serial)?, 1);
        assert!(input.with_first_message(&mut [], serial)?.is_none());
        assert_eq!(
            input.skip_first_exceeded(|header| header.is_none())?,
            Some(true)
        );
        peer.write_all(&[large[16..].to_vec(), small(3)].concat())?;
        assert_eq!(following(&mut input, &connection, &mut [], serial)?, 3);
        Ok(())
    }

    /// Reads until the input holds a complete message, and processes it.
    fn following<R>(
        input_entry: &mut InputConnection<'_>,
        connection: &ConnectionUnix,
        output_result: &mut [Option<OwnedFd>],
        mut execute_processing: impl FnMut(&crate::masthead::MessageText<'_>) -> R,
    ) -> Result<R, ErrorInput> {
        loop {
            if let Some(outcome) =
                input_entry.with_first_message(output_result, &mut execute_processing)?
            {
                return Ok(outcome);
            }
            match input_entry.read_from(connection)? {
                Reading::Bytes(_) => {}
                other_item => panic!("la prueba esperaba bytes y llegó {other_item:?}"),
            }
        }
    }

    // Reject invalid names before either callback can observe the header.
    #[test]
    fn rejects_invalid_incoming_names() -> Result<(), Box<dyn Error>> {
        let mut bytes = correspondence(1, Some(1), &[0]);
        let member = bytes.windows(5).position(|name| name == b"Pasar").unwrap();
        bytes[member] = b'1';

        // Feed the same frame with and without room for its body.
        for size in [bytes.len(), bytes.len() - 4] {
            let mut storage = vec![0; size];
            let mut reception = Reception::new(&mut storage);
            reception.space_free().copy_from_slice(&bytes[..size]);
            reception.confirm(size)?;
            let mut input_entry = InputConnection::new(reception, false);
            let outcome = if size == bytes.len() {
                input_entry.with_first_message(&mut [], |_| ())
            } else {
                input_entry.skip_first_exceeded(|_| ())
            };
            assert!(matches!(
                outcome,
                Err(ErrorInput::Cable(crate::faults::ErrorCable::MemberInvalid))
            ));
        }
        Ok(())
    }

    #[test]
    fn delivers_message_with_a_working_descriptor() -> Result<(), Box<dyn Error>> {
        let (connection, peer) = couple()?;
        let (mut reader, output_writer) = pipe();
        send_with_descriptors(
            &peer,
            &correspondence(1, Some(1), &[0]),
            &[output_writer.as_fd()],
        )?;
        let mut storage = [0_u8; 512];
        let mut input_entry = InputConnection::new(Reception::new(&mut storage), true);
        let mut output_result: [Option<OwnedFd>; 2] = [None, None];

        let serial = following(
            &mut input_entry,
            &connection,
            &mut output_result,
            |correspondence| correspondence.masthead().fixed.serial,
        )?;

        assert_eq!(serial, 1);
        let delivered_value = output_result[0]
            .take()
            .ok_or("falta el descriptor recibido")?;
        assert!(output_result[1].is_none());
        let mut file_item = File::from(delivered_value);
        file_item.write_all(b"hola")?;
        drop(file_item);
        drop(output_writer);
        let mut contents = String::new();
        read_whole(&mut reader, &mut contents)?;
        assert_eq!(contents, "hola");
        assert_eq!(input_entry.long_accumulated(), 0);
        Ok(())
    }

    #[test]
    fn each_message_claims_its_remains_of_order() -> Result<(), Box<dyn Error>> {
        let (connection, peer) = couple()?;
        let (mut reader_one, writer_one) = pipe();
        let (mut reader_two, writer_two) = pipe();
        send_with_descriptors(
            &peer,
            &correspondence(1, Some(1), &[0]),
            &[writer_one.as_fd()],
        )?;
        send_with_descriptors(
            &peer,
            &correspondence(2, Some(1), &[0]),
            &[writer_two.as_fd()],
        )?;
        let mut storage = [0_u8; 512];
        let mut input_entry = InputConnection::new(Reception::new(&mut storage), true);

        for (serial, destination) in [(1, "uno"), (2, "dos")] {
            let mut output_result: [Option<OwnedFd>; 1] = [None];
            let seen_state = following(
                &mut input_entry,
                &connection,
                &mut output_result,
                |correspondence| correspondence.masthead().fixed.serial,
            )?;
            assert_eq!(seen_state, serial);
            let mut file_item = File::from(output_result[0].take().ok_or("falta el descriptor")?);
            file_item.write_all(destination.as_bytes())?;
        }
        drop((writer_one, writer_two));
        let (mut one, mut two) = (String::new(), String::new());
        read_whole(&mut reader_one, &mut one)?;
        read_whole(&mut reader_two, &mut two)?;
        assert_eq!((one.as_str(), two.as_str()), ("uno", "dos"));
        Ok(())
    }

    #[test]
    fn message_split_across_two_reads_arrives_intact() -> Result<(), Box<dyn Error>> {
        let (connection, mut peer) = couple()?;
        let bytes = correspondence(5, None, &[]);
        let mut storage = [0_u8; 512];
        let mut input_entry = InputConnection::new(Reception::new(&mut storage), true);
        peer.write_all(&bytes[..10])?;
        assert_eq!(input_entry.read_from(&connection)?, Reading::Bytes(10));
        assert!(input_entry.with_first_message(&mut [], |_| ())?.is_none());
        peer.write_all(&bytes[10..])?;
        let serial = following(&mut input_entry, &connection, &mut [], |correspondence| {
            correspondence.masthead().fixed.serial
        })?;
        assert_eq!(serial, 5);
        Ok(())
    }

    #[test]
    fn reports_peer_no_data_and_shutdown() -> Result<(), Box<dyn Error>> {
        let (connection, peer) = couple()?;
        let mut storage = [0_u8; 64];
        let mut input_entry = InputConnection::new(Reception::new(&mut storage), true);
        assert_eq!(input_entry.read_from(&connection)?, Reading::WithoutData);
        drop(peer);
        assert_eq!(input_entry.read_from(&connection)?, Reading::ClosedState);
        Ok(())
    }

    #[test]
    fn declaring_more_descriptors_than_received_is_a_violation() -> Result<(), Box<dyn Error>> {
        let (connection, peer) = couple()?;
        let (_reader, output_writer) = pipe();
        send_with_descriptors(
            &peer,
            &correspondence(1, Some(2), &[0, 1]),
            &[output_writer.as_fd()],
        )?;
        let mut storage = [0_u8; 512];
        let mut input_entry = InputConnection::new(Reception::new(&mut storage), true);
        let mut output_result: [Option<OwnedFd>; 2] = [None, None];

        let error =
            following(&mut input_entry, &connection, &mut output_result, |_| ()).unwrap_err();

        assert!(matches!(
            error,
            ErrorInput::DescriptorsMissing {
                declared: 2,
                incoming: 1
            }
        ));
        assert!(!error.only_discard_a_message());
        assert!(output_result.iter().all(Option::is_none));
        Ok(())
    }

    #[test]
    fn undeclared_message_descriptors_are_a_protocol_violation() -> Result<(), Box<dyn Error>> {
        let (connection, peer) = couple()?;
        let (_reader, output_writer) = pipe();
        send_with_descriptors(
            &peer,
            &correspondence(1, None, &[]),
            &[output_writer.as_fd()],
        )?;
        let mut storage = [0_u8; 512];
        let mut input_entry = InputConnection::new(Reception::new(&mut storage), true);

        let error = following(&mut input_entry, &connection, &mut [], |_| ()).unwrap_err();

        assert!(matches!(
            error,
            ErrorInput::DescriptorsLeftovers {
                remaining_excess: 1
            }
        ));
        Ok(())
    }

    #[test]
    fn declaring_descriptors_without_negotiation_is_a_violation() -> Result<(), Box<dyn Error>> {
        let (connection, peer) = couple()?;
        let (_reader, output_writer) = pipe();
        send_with_descriptors(
            &peer,
            &correspondence(1, Some(1), &[0]),
            &[output_writer.as_fd()],
        )?;
        let mut storage = [0_u8; 512];
        let mut input_entry = InputConnection::new(Reception::new(&mut storage), false);
        let mut output_result: [Option<OwnedFd>; 1] = [None];

        let error =
            following(&mut input_entry, &connection, &mut output_result, |_| ()).unwrap_err();

        assert!(matches!(
            error,
            ErrorInput::DescriptorsWithoutNegotiate { declared: 1 }
        ));
        Ok(())
    }

    #[test]
    fn no_space_for_output_preserves_descriptors() -> Result<(), Box<dyn Error>> {
        let (connection, peer) = couple()?;
        let (_reader, output_writer) = pipe();
        send_with_descriptors(
            &peer,
            &correspondence(1, Some(1), &[0]),
            &[output_writer.as_fd()],
        )?;
        let mut storage = [0_u8; 512];
        let mut input_entry = InputConnection::new(Reception::new(&mut storage), true);

        let error = following(&mut input_entry, &connection, &mut [], |_| ()).unwrap_err();
        assert!(matches!(
            error,
            ErrorInput::OutputInsufficient {
                declared: 1,
                available_items: 0
            }
        ));

        // With enough room the same message is delivered.
        let mut output_result: [Option<OwnedFd>; 1] = [None];
        let serial = following(
            &mut input_entry,
            &connection,
            &mut output_result,
            |correspondence| correspondence.masthead().fixed.serial,
        )?;
        assert_eq!(serial, 1);
        assert!(output_result[0].is_some());
        Ok(())
    }

    #[test]
    fn seventy_descriptors_discard_only_its_message_and_the_stream_continues()
    -> Result<(), Box<dyn Error>> {
        // Regression: an application that sent 70 descriptors cut the connection and left the
        // reader mute.
        let (connection, peer) = couple()?;
        let (_reader, output_writer) = pipe();
        let seventy: Vec<std::os::fd::BorrowedFd<'_>> =
            (0..70).map(|_| output_writer.as_fd()).collect();
        let indices: Vec<u32> = (0..70).collect();
        send_with_descriptors(&peer, &correspondence(1, Some(70), &indices), &seventy)?;
        send_with_descriptors(&peer, &correspondence(2, None, &[]), &[])?;
        let mut storage = [0_u8; 1024];
        let mut input_entry = InputConnection::new(Reception::new(&mut storage), true);
        let mut output_result: Vec<Option<OwnedFd>> = (0..70).map(|_| None).collect();

        let error =
            following(&mut input_entry, &connection, &mut output_result, |_| ()).unwrap_err();
        assert!(error.only_discard_a_message(), "{error}");
        assert!(output_result.iter().all(Option::is_none));

        let serial = following(&mut input_entry, &connection, &mut [], |correspondence| {
            correspondence.masthead().fixed.serial
        })?;
        assert_eq!(serial, 2);
        Ok(())
    }

    // An index without its descriptor spoils one message, and its own descriptors are closed.
    #[test]
    fn an_unreadable_body_discards_only_its_message() -> Result<(), Box<dyn Error>> {
        let (connection, peer) = couple()?;
        let (mut reader, output_writer) = pipe();
        send_with_descriptors(
            &peer,
            &correspondence(1, Some(1), &[7]),
            &[output_writer.as_fd()],
        )?;
        drop(output_writer);
        send_with_descriptors(&peer, &correspondence(2, None, &[]), &[])?;
        let mut storage = [0_u8; 512];
        let mut input_entry = InputConnection::new(Reception::new(&mut storage), true);
        let mut output_result: [Option<OwnedFd>; 1] = [None];

        let error =
            following(&mut input_entry, &connection, &mut output_result, |_| ()).unwrap_err();
        assert!(matches!(error, ErrorInput::MessageUnreadable), "{error}");
        assert!(output_result[0].is_none());

        let serial = following(&mut input_entry, &connection, &mut [], |correspondence| {
            correspondence.masthead().fixed.serial
        })?;
        assert_eq!(serial, 2);
        // nobody keeps the other end of the pipe once the message is dropped
        read_whole(&mut reader, &mut String::new())?;
        Ok(())
    }

    // Three messages wait. The first one and the last one lost their descriptors, and the one in the middle
    // keeps its own.
    #[test]
    fn two_losses_keep_the_descriptors_of_the_message_between_them() -> Result<(), Box<dyn Error>> {
        let (connection, peer) = couple()?;
        let mut storage = [0_u8; 4096];
        let mut input_entry = InputConnection::new(Reception::new(&mut storage), true);
        let (mut middle, middle_writer) = pipe();
        let (_other, other_writer) = pipe();
        for (serial, count, writer) in [
            (1, 70, &other_writer),
            (2, 64, &middle_writer),
            (3, 64, &other_writer),
        ] {
            let carried: Vec<_> = (0..count).map(|_| writer.as_fd()).collect();
            let indices: Vec<u32> = (0..count).collect();
            let message = correspondence(serial, Some(count), &indices);
            send_with_descriptors(&peer, &message, &carried)?;
            assert!(matches!(
                input_entry.read_from(&connection)?,
                Reading::Bytes(_)
            ));
        }
        drop((middle_writer, other_writer));
        let mut given: Vec<Option<OwnedFd>> = (0..70).map(|_| None).collect();
        let lost = input_entry.with_first_message(&mut given, |_| ());
        assert!(matches!(lost, Err(ErrorInput::DescriptorsLost)));
        let serial = input_entry
            .with_first_message(&mut given, |message| message.masthead().fixed.serial)?;
        assert_eq!((serial, given.iter().flatten().count()), (Some(2), 64));
        for descriptor in given.iter_mut().filter_map(Option::take) {
            File::from(descriptor).write_all(b"x")?;
        }
        let mut text = String::new();
        read_whole(&mut middle, &mut text)?;
        assert_eq!(text.len(), 64);
        let lost = input_entry.with_first_message(&mut given, |_| ());
        assert!(matches!(lost, Err(ErrorInput::DescriptorsLost)));
        assert_eq!(input_entry.long_accumulated(), 0);
        Ok(())
    }

    fn serial_of(message: &MessageText<'_>) -> u32 {
        message.masthead().fixed.serial
    }

    #[test]
    fn loss_is_attributed_to_affected_message_not_the_previous_one() -> Result<(), Box<dyn Error>> {
        let (connection, peer) = couple()?;
        let (mut reader, output_writer) = pipe();
        let seventy: Vec<std::os::fd::BorrowedFd<'_>> =
            (0..70).map(|_| output_writer.as_fd()).collect();
        let indices: Vec<u32> = (0..70).collect();
        let mut storage = [0_u8; 2048];
        let mut input_entry = InputConnection::new(Reception::new(&mut storage), true);
        // The first arrives fine and is left undelivered; the second loses its descriptors.
        let first = correspondence(1, Some(1), &[0]);
        send_with_descriptors(&peer, &first, &[output_writer.as_fd()])?;
        assert!(matches!(
            input_entry.read_from(&connection)?,
            Reading::Bytes(_)
        ));
        send_with_descriptors(&peer, &correspondence(2, Some(70), &indices), &seventy)?;
        send_with_descriptors(&peer, &correspondence(3, None, &[]), &[])?;
        assert!(matches!(
            input_entry.read_from(&connection)?,
            Reading::Bytes(_)
        ));

        let mut given: [Option<OwnedFd>; 1] = [None];
        let serial = input_entry.with_first_message(&mut given, serial_of)?;
        assert_eq!(serial, Some(1));
        let mut file_item = File::from(given[0].take().ok_or("falta el descriptor del primero")?);
        file_item.write_all(b"ok")?;
        drop((file_item, output_writer));
        let mut contents = String::new();
        read_whole(&mut reader, &mut contents)?;
        assert_eq!(contents, "ok");

        let mut large: Vec<Option<OwnedFd>> = (0..70).map(|_| None).collect();
        let error = input_entry
            .with_first_message(&mut large, |_| ())
            .unwrap_err();
        assert!(error.only_discard_a_message(), "{error}");
        let serial = following(&mut input_entry, &connection, &mut [], serial_of)?;
        assert_eq!(serial, 3);
        Ok(())
    }
}
