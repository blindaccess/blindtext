//! Reads messages from a unix connection, with the descriptors that accompany them.
//!
//! Each read is a `recvmsg` that writes directly into the free queue of the [`Recepcion`] and
//! collects the `SCM_RIGHTS` descriptors into a fixed queue, without allocating memory. When a
//! message is delivered, its header's `UNIX_FDS` field is checked against the received descriptors:
//! the message claims the first `UNIX_FDS` of the queue, in order.
//!
//! If the kernel or the limits force closing descriptors (more than 64 in one read, or the queue
//! full), the bytes are kept and the stream stays synchronized: only the message that carried them
//! is discarded, and it is reported with [`ErrorEntrada::DescriptoresPerdidos`].

use std::io;
use std::os::fd::OwnedFd;

use ffi_linux::{ErrorReception as ErrorDescriptors, MAX_DESCRIPTORS_RECEIVED};
use thiserror::Error;

use crate::connection::ConnectionUnix;
use crate::faults::ErrorCable;
use crate::masthead::{Header, MessageText};
use crate::reception::{ErrorReception, Reception};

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

/// Fixed queue of received descriptors that no message has claimed yet.
struct QueueDescriptors {
    /// The first `cantidad` are `Some`, in arrival order; the rest are `None`.
    slots: [Option<OwnedFd>; MAX_DESCRIPTORS_RECEIVED],
    quantity: usize,
    /// Reads that closed descriptors and have not yet been attributed to a message.
    losses: usize,
    /// Descriptors that were already in the queue when the loss occurred. They belong to messages
    /// earlier than the one that lost them, and those messages claim them first.
    before_of_the_loss: usize,
}

impl QueueDescriptors {
    fn new_instance() -> Self {
        Self {
            slots: std::array::from_fn(|_| None),
            quantity: 0,
            losses: 0,
            before_of_the_loss: 0,
        }
    }

    /// Takes out the oldest descriptor. Whoever receives it owns it.
    fn remove_first(&mut self) -> Option<OwnedFd> {
        let first_element = self.slots.first_mut()?.take()?;
        self.slots.rotate_left(1);
        self.quantity = self.quantity.saturating_sub(1);
        Some(first_element)
    }

    fn register_entry(&mut self, incoming: usize, lost_items: bool) {
        if lost_items {
            if self.losses == 0 {
                self.before_of_the_loss = self.quantity;
            }
            self.losses = self.losses.saturating_add(1);
        } else {
            self.quantity = self.quantity.saturating_add(incoming);
        }
    }

    /// Delivers to `salida` the descriptors the message declares, or says why it cannot.
    fn claim(
        &mut self,
        declared: u32,
        negotiated: bool,
        output_result: &mut [Option<OwnedFd>],
    ) -> Result<(), ErrorInput> {
        if declared == 0 {
            return Ok(());
        }
        if !negotiated {
            return Err(ErrorInput::DescriptorsWithoutNegotiate { declared });
        }
        let how_many = usize::try_from(declared).unwrap_or(usize::MAX);
        if self.losses > 0 && how_many > self.before_of_the_loss {
            // This message owns the loss: the earlier ones were left over.
            for _ in 0..self.before_of_the_loss {
                drop(self.remove_first());
            }
            self.losses = self.losses.saturating_sub(1);
            self.before_of_the_loss = 0;
            return Err(ErrorInput::DescriptorsLost);
        }
        if how_many > self.quantity {
            return Err(ErrorInput::DescriptorsMissing {
                declared,
                incoming: self.quantity,
            });
        }
        let available_items = output_result
            .iter()
            .filter(|slot_index| slot_index.is_none())
            .count();
        if how_many > available_items {
            return Err(ErrorInput::OutputInsufficient {
                declared,
                available_items,
            });
        }
        for slot_index in output_result
            .iter_mut()
            .filter(|slot_index| slot_index.is_none())
            .take(how_many)
        {
            *slot_index = self.remove_first();
        }
        if self.losses > 0 {
            self.before_of_the_loss = self.before_of_the_loss.saturating_sub(how_many);
        }
        Ok(())
    }

    /// Takes the descriptors of a message that is left out, and closes them.
    fn drop_claimed(&mut self, declared: u32, negotiated: bool) -> Result<(), ErrorInput> {
        let mut unused: [Option<OwnedFd>; MAX_DESCRIPTORS_RECEIVED] = std::array::from_fn(|_| None);
        match self.claim(declared, negotiated, &mut unused) {
            Ok(()) | Err(ErrorInput::DescriptorsLost) => Ok(()),
            Err(error) => Err(error),
        }
    }

    /// With an empty reception there cannot be descriptors without an owner: every message that
    /// carried them has already been delivered.
    fn require_without_leftovers(&self, bytes_pending: usize) -> Result<(), ErrorInput> {
        if bytes_pending == 0 && (self.quantity > 0 || self.losses > 0) {
            return Err(ErrorInput::DescriptorsLeftovers {
                remaining_excess: self.quantity.saturating_add(self.losses),
            });
        }
        Ok(())
    }
}

/// A complete message, with the descriptors that it declares.
enum Opened<'a> {
    Readable(MessageText<'a>, u32),
    Unreadable(u32),
}

// Separate a message that only has to be left out from a stream that cannot be followed.
fn open_message(bytes: &[u8], waiting: usize) -> Result<Opened<'_>, ErrorInput> {
    let correspondence = match MessageText::decode_message(bytes) {
        Ok(correspondence) => correspondence,
        // The daemon starts the count of nested lists again in each structure, so it forwards
        // signatures that are too deep here. Without descriptors nothing else can be out of step.
        Err(ErrorCable::DepthListsExceeded) if waiting == 0 => return Ok(Opened::Unreadable(0)),
        Err(error) => return Err(error.into()),
    };
    let data_fields = &correspondence.masthead().data_fields;
    data_fields.validate_names()?;
    let declared = data_fields.amount_descriptors();
    Ok(if correspondence.validate_input().is_ok() {
        Opened::Readable(correspondence, declared)
    } else {
        Opened::Unreadable(declared)
    })
}

/// Message reception for a connection, with its descriptor queue.
pub struct InputConnection<'a> {
    reception: Reception<'a>,
    descriptors: QueueDescriptors,
    negotiated: bool,
}

impl<'a> InputConnection<'a> {
    /// Takes a reception, which may carry the bytes left over from authentication.
    /// `descriptores_negociados` is the result of `autenticar_conexion`: without it, a message that
    /// declares descriptors is a violation.
    #[must_use]
    pub fn new_instance(reception: Reception<'a>, descriptors_negotiated: bool) -> Self {
        Self {
            reception,
            descriptors: QueueDescriptors::new_instance(),
            negotiated: descriptors_negotiated,
        }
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
    /// with `BuferLleno`, because an empty buffer would make the socket answer zero, as if it had
    /// closed.
    ///
    /// # Errors
    /// Socket errors, fixed header errors, or `BuferLleno`. `EAGAIN` is not an error: it is
    /// [`Lectura::SinDatos`], and `EINTR` is retried.
    pub fn read_from(&mut self, connection: &ConnectionUnix) -> Result<Reading, ErrorInput> {
        let free = self.reception.space_free();
        if free.is_empty() {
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

    /// If the first message is larger than the whole reception buffer and its header has already
    /// arrived, it passes that header to `procesar`, discards the descriptors it carries, and skips
    /// the message: bytes that have already arrived are forgotten, and those still missing are read
    /// and thrown away without being stored or allocating memory. The connection stays synchronized
    /// for the next message. Returns `None` if the first message fits or if part of its header is
    /// missing.
    ///
    /// # Errors
    /// Header or descriptor errors, which force cutting the connection.
    pub fn skip_first_exceeded<R>(
        &mut self,
        execute_processing: impl FnOnce(&Header<'_>) -> R,
    ) -> Result<Option<R>, ErrorInput> {
        let Some((_, header_state)) = self.reception.first_exceeded()? else {
            return Ok(None);
        };
        let masthead = Header::decode_message(header_state)?;
        masthead.data_fields.validate_names()?;
        let outcome = execute_processing(&masthead);
        let declared = masthead.data_fields.amount_descriptors();
        self.descriptors.drop_claimed(declared, self.negotiated)?;
        self.reception.discard_exceeded()?;
        self.descriptors
            .require_without_leftovers(self.reception.long_accumulated())?;
        Ok(Some(outcome))
    }

    /// Delivers the first complete message to `procesar`, together with its descriptors in
    /// `salida`, and consumes it. Returns `None` if there is not yet a complete message.
    ///
    /// The message claims the first `UNIX_FDS` descriptors of the queue. `salida` needs at least
    /// that many empty slots, and `procesar` becomes their owner on return.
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
        let (correspondence, declared) = match open_message(bytes, self.descriptors.quantity)? {
            Opened::Readable(correspondence, declared) => (correspondence, declared),
            Opened::Unreadable(declared) => {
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
            Err(ErrorInput::DescriptorsLost) => None,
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
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{Duration, Instant};

    use ffi_linux::send_with_descriptors;

    use super::{ErrorInput, InputConnection, Reading};
    use crate::connection::ConnectionUnix;
    use crate::masthead::{DataFields, Flags, TypeMessage};
    use crate::order::OrderBytes;
    use crate::outgoing_message::WriterMessage;
    use crate::reception::Reception;
    use crate::signature::MethodSignature;

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    /// One production end and the other end, for testing.
    fn couple() -> Result<(ConnectionUnix, UnixStream), Box<dyn Error>> {
        let file_path = std::env::temp_dir().join(format!(
            "blindtext-entrada-{}-{}.sock",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let server = UnixListener::bind(&file_path)?;
        let direction_value = format!("unix:path={}", file_path.display());
        let mut connection = ConnectionUnix::establish_connection(
            &direction_value,
            Instant::now() + Duration::from_secs(1),
        )?;
        let (peer, _) = server.accept()?;
        assert!(connection.confirm_connection()?);
        std::fs::remove_file(file_path)?;
        Ok((connection, peer))
    }

    /// Method call without a reply that declares `descriptores` and carries `indices` as `h`.
    fn correspondence(serial: u32, descriptors: Option<u32>, indices: &[u32]) -> Vec<u8> {
        let mut buffer_data = [0_u8; 512];
        let signature = "h".repeat(indices.len());
        let mut data_fields = DataFields::call_method(
            Some("org.blindtext.Destination"),
            crate::string::DirectoryPath::new_instance(b"/org/blindtext").unwrap(),
            "org.blindtext.Interface",
            "Pasar",
            MethodSignature::new_instance(signature.as_bytes()).unwrap(),
        );
        data_fields.descriptors = descriptors;
        let mut output_writer = WriterMessage::new_item(
            &mut buffer_data,
            OrderBytes::Small,
            TypeMessage::CallMethod,
            Flags::WITHOUT_RESPONSE,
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
    fn cano() -> (std::io::PipeReader, std::io::PipeWriter) {
        std::io::pipe().unwrap()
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
            let mut reception = Reception::new_instance(&mut storage);
            reception.space_free().copy_from_slice(&bytes[..size]);
            reception.confirm(size)?;
            let mut input_entry = InputConnection::new_instance(reception, false);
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
        let (mut reader, output_writer) = cano();
        send_with_descriptors(
            &peer,
            &correspondence(1, Some(1), &[0]),
            &[output_writer.as_fd()],
        )?;
        let mut storage = [0_u8; 512];
        let mut input_entry =
            InputConnection::new_instance(Reception::new_instance(&mut storage), true);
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
        let mut spoken_text = String::new();
        reader.read_to_string(&mut spoken_text)?;
        assert_eq!(spoken_text, "hola");
        assert_eq!(input_entry.long_accumulated(), 0);
        Ok(())
    }

    #[test]
    fn each_message_claims_its_descriptors_in_order() -> Result<(), Box<dyn Error>> {
        let (connection, peer) = couple()?;
        let (mut reader_one, writer_one) = cano();
        let (mut reader_two, writer_two) = cano();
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
        let mut input_entry =
            InputConnection::new_instance(Reception::new_instance(&mut storage), true);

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
        reader_one.read_to_string(&mut one)?;
        reader_two.read_to_string(&mut two)?;
        assert_eq!((one.as_str(), two.as_str()), ("uno", "dos"));
        Ok(())
    }

    #[test]
    fn message_split_across_two_reads_arrives_intact() -> Result<(), Box<dyn Error>> {
        let (connection, mut peer) = couple()?;
        let bytes = correspondence(5, None, &[]);
        let mut storage = [0_u8; 512];
        let mut input_entry =
            InputConnection::new_instance(Reception::new_instance(&mut storage), true);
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
        let mut input_entry =
            InputConnection::new_instance(Reception::new_instance(&mut storage), true);
        assert_eq!(input_entry.read_from(&connection)?, Reading::WithoutData);
        drop(peer);
        assert_eq!(input_entry.read_from(&connection)?, Reading::ClosedState);
        Ok(())
    }

    #[test]
    fn declaring_more_descriptors_than_received_is_a_violation() -> Result<(), Box<dyn Error>> {
        let (connection, peer) = couple()?;
        let (_reader, output_writer) = cano();
        send_with_descriptors(
            &peer,
            &correspondence(1, Some(2), &[0, 1]),
            &[output_writer.as_fd()],
        )?;
        let mut storage = [0_u8; 512];
        let mut input_entry =
            InputConnection::new_instance(Reception::new_instance(&mut storage), true);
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
        let (_reader, output_writer) = cano();
        send_with_descriptors(
            &peer,
            &correspondence(1, None, &[]),
            &[output_writer.as_fd()],
        )?;
        let mut storage = [0_u8; 512];
        let mut input_entry =
            InputConnection::new_instance(Reception::new_instance(&mut storage), true);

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
        let (_reader, output_writer) = cano();
        send_with_descriptors(
            &peer,
            &correspondence(1, Some(1), &[0]),
            &[output_writer.as_fd()],
        )?;
        let mut storage = [0_u8; 512];
        let mut input_entry =
            InputConnection::new_instance(Reception::new_instance(&mut storage), false);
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
        let (_reader, output_writer) = cano();
        send_with_descriptors(
            &peer,
            &correspondence(1, Some(1), &[0]),
            &[output_writer.as_fd()],
        )?;
        let mut storage = [0_u8; 512];
        let mut input_entry =
            InputConnection::new_instance(Reception::new_instance(&mut storage), true);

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
        let (_reader, output_writer) = cano();
        let seventy: Vec<std::os::fd::BorrowedFd<'_>> =
            (0..70).map(|_| output_writer.as_fd()).collect();
        let indices: Vec<u32> = (0..70).collect();
        send_with_descriptors(&peer, &correspondence(1, Some(70), &indices), &seventy)?;
        send_with_descriptors(&peer, &correspondence(2, None, &[]), &[])?;
        let mut storage = [0_u8; 1024];
        let mut input_entry =
            InputConnection::new_instance(Reception::new_instance(&mut storage), true);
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
        let (_reader, output_writer) = cano();
        send_with_descriptors(
            &peer,
            &correspondence(1, Some(1), &[7]),
            &[output_writer.as_fd()],
        )?;
        send_with_descriptors(&peer, &correspondence(2, None, &[]), &[])?;
        let mut storage = [0_u8; 512];
        let mut input_entry =
            InputConnection::new_instance(Reception::new_instance(&mut storage), true);
        let mut output_result: [Option<OwnedFd>; 1] = [None];

        let error =
            following(&mut input_entry, &connection, &mut output_result, |_| ()).unwrap_err();
        assert!(matches!(error, ErrorInput::MessageUnreadable), "{error}");
        assert!(output_result[0].is_none());

        let serial = following(&mut input_entry, &connection, &mut [], |correspondence| {
            correspondence.masthead().fixed.serial
        })?;
        assert_eq!(serial, 2);
        Ok(())
    }

    #[test]
    fn loss_is_attributed_to_affected_message_not_the_previous_one() -> Result<(), Box<dyn Error>> {
        let (connection, peer) = couple()?;
        let (mut reader, output_writer) = cano();
        let seventy: Vec<std::os::fd::BorrowedFd<'_>> =
            (0..70).map(|_| output_writer.as_fd()).collect();
        let indices: Vec<u32> = (0..70).collect();
        let mut storage = [0_u8; 2048];
        let mut input_entry =
            InputConnection::new_instance(Reception::new_instance(&mut storage), true);
        // The first arrives fine and is left undelivered; the second loses its descriptors.
        send_with_descriptors(
            &peer,
            &correspondence(1, Some(1), &[0]),
            &[output_writer.as_fd()],
        )?;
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

        let mut output_result: [Option<OwnedFd>; 1] = [None];
        let first_element = input_entry
            .with_first_message(&mut output_result, |correspondence| {
                correspondence.masthead().fixed.serial
            })?;
        assert_eq!(first_element, Some(1));
        let mut file_item = File::from(
            output_result[0]
                .take()
                .ok_or("falta el descriptor del primero")?,
        );
        file_item.write_all(b"ok")?;
        drop((file_item, output_writer));
        let mut spoken_text = String::new();
        reader.read_to_string(&mut spoken_text)?;
        assert_eq!(spoken_text, "ok");

        let mut large: Vec<Option<OwnedFd>> = (0..70).map(|_| None).collect();
        let error = input_entry
            .with_first_message(&mut large, |_| ())
            .unwrap_err();
        assert!(error.only_discard_a_message(), "{error}");
        let serial = following(&mut input_entry, &connection, &mut [], |correspondence| {
            correspondence.masthead().fixed.serial
        })?;
        assert_eq!(serial, 3);
        Ok(())
    }
}
