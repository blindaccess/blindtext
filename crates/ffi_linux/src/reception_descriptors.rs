//! Bounded reception of unix descriptors via `SCM_RIGHTS`.

use std::error::Error;
use std::fmt::{Display, Formatter};
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, OwnedFd};

use rustix::io::{Errno, IoSliceMut};
use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, ReturnFlags, recvmsg};

/// Maximum number of descriptors examined in one reception.
pub const MAX_DESCRIPTORS_RECEIVED: usize = 64;

const SIZE_CONTROL: usize = rustix::cmsg_space!(ScmRights(MAX_DESCRIPTORS_RECEIVED));

/// Result of a reception of data and descriptors.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct ResultReception {
    /// Bytes copied into the caller's data buffer.
    pub bytes: usize,
    /// New descriptors placed in the caller's empty slots.
    pub descriptors: usize,
    /// Some descriptors could not be delivered and were closed. The bytes are still valid: the
    /// stream stays in sync and the caller discards only the message carrying them.
    pub descriptors_lost: bool,
}

/// Reasons why a descriptor reception could not be completed.
#[derive(Debug, Eq, PartialEq)]
pub enum ErrorReception {
    /// Error returned by `recvmsg`, such as `EAGAIN` when no data is available.
    Platform(Errno),
    /// The data message exceeded the buffer and part of it was discarded. Only occurs on datagram
    /// sockets: on a stream the kernel never truncates.
    DataTruncated,
}

impl Display for ErrorReception {
    fn fmt(&self, value_format: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Platform(error) => write!(value_format, "falló recvmsg: {error}"),
            Self::DataTruncated => write!(value_format, "se truncaron los datos recibidos"),
        }
    }
}

impl Error for ErrorReception {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Platform(error) => Some(error),
            Self::DataTruncated => None,
        }
    }
}

/// Receives data and descriptors without allocating memory.
///
/// The control occupies a fixed buffer of [`MAX_DESCRIPTORS_RECEIVED`] descriptors on the stack.
/// `MSG_CMSG_CLOEXEC` is requested so that each received descriptor has `close-on-exec`. The
/// descriptors are added, in order, only to `None` slots of `output_result`; the existing `Some` slots
/// remain intact.
///
/// Received bytes are never lost due to a descriptor problem: if the control was truncated
/// (`MSG_CTRUNC`), if more descriptors arrived than the fixed limit, or if `output_result` lacks empty
/// slots for all of them, all received descriptors are closed, `output_result` does not change and `Ok` is
/// returned with `descriptors_lost` set to `true`. Thus a sender that sends too many does not
/// desynchronize the stream: the caller discards the affected message and keeps reading.
///
/// # Errors
/// Returns `Platform` with the `errno` of `recvmsg`, including `EAGAIN`, and `DataTruncated` if the
/// kernel reports `MSG_TRUNC`; in that case the received descriptors are also closed.
pub fn receive_descriptors<Fd: AsFd>(
    socket: Fd,
    project_data: &mut [u8],
    output_result: &mut [Option<OwnedFd>],
) -> Result<ResultReception, ErrorReception> {
    let mut space_control = [MaybeUninit::<u8>::uninit(); SIZE_CONTROL];
    let mut control = RecvAncillaryBuffer::new(&mut space_control);
    let mut segment_collection = [IoSliceMut::new(project_data)];
    let delivered_value = recvmsg(
        socket,
        &mut segment_collection,
        &mut control,
        RecvFlags::CMSG_CLOEXEC,
    )
    .map_err(ErrorReception::Platform)?;

    // The kernel already installed the descriptors, so they are always collected.
    let mut incoming = Incoming::collect(&mut control);
    if delivered_value.flags.contains(ReturnFlags::TRUNC) {
        return Err(ErrorReception::DataTruncated);
    }

    let available_items = output_result.iter().filter(|slot| slot.is_none()).count();
    let lost_items = incoming.overage
        || delivered_value.flags.contains(ReturnFlags::CTRUNC)
        || incoming.quantity > available_items;
    if lost_items {
        return Ok(ResultReception {
            bytes: delivered_value.bytes,
            descriptors: 0,
            descriptors_lost: true,
        });
    }

    let received = incoming.descriptors.iter_mut().take(incoming.quantity);
    let available = output_result.iter_mut().filter(|slot| slot.is_none());
    for (descriptor, slot) in received.zip(available) {
        *slot = descriptor.take();
    }

    Ok(ResultReception {
        bytes: delivered_value.bytes,
        descriptors: incoming.quantity,
        descriptors_lost: false,
    })
}

/// The descriptors of one reception, before they are delivered.
struct Incoming {
    descriptors: [Option<OwnedFd>; MAX_DESCRIPTORS_RECEIVED],
    quantity: usize,
    /// More arrived than the limit; those are already closed.
    overage: bool,
}

impl Incoming {
    /// Takes all the descriptors that the control brought.
    fn collect(control: &mut RecvAncillaryBuffer<'_>) -> Self {
        let mut incoming = Self {
            descriptors: std::array::from_fn(|_| None),
            quantity: 0,
            overage: false,
        };
        for message in control.drain() {
            if let RecvAncillaryMessage::ScmRights(received) = message {
                received.for_each(|descriptor| incoming.keep(descriptor));
            }
        }
        incoming
    }

    /// Keeps one descriptor, or closes it if there is no room.
    fn keep(&mut self, descriptor: OwnedFd) {
        if let Some(slot) = self.descriptors.get_mut(self.quantity) {
            *slot = Some(descriptor);
            self.quantity = self.quantity.saturating_add(1);
        } else {
            self.overage = true;
        }
    }
}

#[cfg(test)]
mod test_suite {
    use std::error::Error;
    use std::fs::{File, OpenOptions, read_dir, read_link, remove_file};
    use std::io::IoSlice;
    use std::mem::MaybeUninit;
    use std::os::fd::{AsFd, AsRawFd, OwnedFd};
    use std::sync::atomic::{AtomicU64, Ordering};

    use rustix::io::{Errno, FdFlags, fcntl_getfd};
    use rustix::net::{
        AddressFamily, SendAncillaryBuffer, SendAncillaryMessage, SendFlags, SocketFlags,
        SocketType, sendmsg, socketpair,
    };

    use super::{ErrorReception, MAX_DESCRIPTORS_RECEIVED, ResultReception, receive_descriptors};
    use crate::send_bytes;

    static COUNTER_FILES: AtomicU64 = AtomicU64::new(0);

    fn open_pair(value_type: SocketType) -> rustix::io::Result<(OwnedFd, OwnedFd)> {
        socketpair(AddressFamily::UNIX, value_type, SocketFlags::NONBLOCK, None)
    }

    fn dispatch_descriptors(
        socket: &OwnedFd,
        descriptors: &[std::os::fd::BorrowedFd<'_>],
        project_data: &[u8],
    ) -> rustix::io::Result<usize> {
        let mut space = [MaybeUninit::<u8>::uninit();
            rustix::cmsg_space!(ScmRights(MAX_DESCRIPTORS_RECEIVED + 16))];
        let mut control = SendAncillaryBuffer::new(&mut space);
        if !control.push(SendAncillaryMessage::ScmRights(descriptors)) {
            return Err(Errno::NOBUFS);
        }
        let segment_collection = [IoSlice::new(project_data)];
        sendmsg(
            socket,
            &segment_collection,
            &mut control,
            SendFlags::empty(),
        )
    }

    fn open_file_unique() -> std::io::Result<File> {
        let file_path = std::env::temp_dir().join(format!(
            "blindtext-fd-recibido-{}-{}",
            std::process::id(),
            COUNTER_FILES.fetch_add(1, Ordering::Relaxed)
        ));
        let file_item = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&file_path)?;
        remove_file(file_path)?;
        Ok(file_item)
    }

    fn count_references_file(file_item: &File) -> std::io::Result<usize> {
        let descriptor = format!("/proc/self/fd/{}", file_item.as_raw_fd());
        let identity = read_link(descriptor)?;
        let mut quantity = 0;
        for input_entry in read_dir("/proc/self/fd")? {
            if let Ok(file_path) = read_link(input_entry?.path())
                && file_path == identity
            {
                quantity += 1;
            }
        }
        Ok(quantity)
    }

    #[test]
    fn receives_cloexec_descriptor_and_preserves_occupied_slots() -> Result<(), Box<dyn Error>> {
        let (receiver, emitter) = open_pair(SocketType::STREAM)?;
        let source_object = open_file_unique()?;
        let existing_items = File::open("/dev/null")?;
        let descriptor_existing = existing_items.as_raw_fd();
        dispatch_descriptors(&emitter, &[source_object.as_fd()], b"x")?;

        let mut project_data = [0; 8];
        let mut output_result = [Some(OwnedFd::from(existing_items)), None];
        let outcome = receive_descriptors(&receiver, &mut project_data, &mut output_result)?;

        assert_eq!(outcome.bytes, 1);
        assert_eq!(outcome.descriptors, 1);
        assert!(!outcome.descriptors_lost);
        assert_eq!(project_data[0], b'x');
        assert_eq!(
            output_result[0].as_ref().map(AsRawFd::as_raw_fd),
            Some(descriptor_existing)
        );
        let delivered_value = output_result[1]
            .as_ref()
            .ok_or("falta el descriptor recibido")?;
        assert!(fcntl_getfd(delivered_value)?.contains(FdFlags::CLOEXEC));
        Ok(())
    }

    #[test]
    fn preserves_bytes_and_closes_fds_when_control_data_is_truncated() -> Result<(), Box<dyn Error>>
    {
        let (receiver, emitter) = open_pair(SocketType::STREAM)?;
        let source_object = open_file_unique()?;
        let delivered_items: [std::os::fd::BorrowedFd<'_>; MAX_DESCRIPTORS_RECEIVED + 16] =
            std::array::from_fn(|_| source_object.as_fd());
        dispatch_descriptors(&emitter, &delivered_items, b"x")?;
        let before = count_references_file(&source_object)?;
        let mut project_data = [0; 8];
        let mut output_result: [Option<OwnedFd>; 2] = std::array::from_fn(|_| None);

        let outcome = receive_descriptors(&receiver, &mut project_data, &mut output_result)?;

        assert_eq!(
            outcome,
            ResultReception {
                bytes: 1,
                descriptors: 0,
                descriptors_lost: true,
            }
        );
        assert_eq!(project_data[0], b'x');
        assert!(output_result.iter().all(Option::is_none));
        assert_eq!(count_references_file(&source_object)?, before);
        Ok(())
    }

    #[test]
    fn seventy_descriptors_do_not_desynchronize_stream() -> Result<(), Box<dyn Error>> {
        // Regression: before, a control error discarded the bytes and left the reader mute.
        let (receiver, emitter) = open_pair(SocketType::STREAM)?;
        let source_object = open_file_unique()?;
        let delivered_items: [std::os::fd::BorrowedFd<'_>; 70] =
            std::array::from_fn(|_| source_object.as_fd());
        let before = count_references_file(&source_object)?;
        dispatch_descriptors(&emitter, &delivered_items, b"primero")?;
        send_bytes(&emitter, b"segundo")?;
        let mut project_data = [0; 64];
        let mut output_result: [Option<OwnedFd>; 70] = std::array::from_fn(|_| None);

        let first_element = receive_descriptors(&receiver, &mut project_data, &mut output_result)?;
        assert!(first_element.descriptors_lost);
        assert_eq!(first_element.bytes, 7);
        assert_eq!(&project_data[..7], b"primero");

        let second_item = receive_descriptors(&receiver, &mut project_data, &mut output_result)?;
        assert!(!second_item.descriptors_lost);
        assert_eq!(second_item.bytes, 7);
        assert_eq!(&project_data[..7], b"segundo");
        assert!(output_result.iter().all(Option::is_none));
        assert_eq!(count_references_file(&source_object)?, before);
        Ok(())
    }

    #[test]
    fn preserves_bytes_and_closes_received_fds_when_output_slots_are_full()
    -> Result<(), Box<dyn Error>> {
        let (receiver, emitter) = open_pair(SocketType::STREAM)?;
        let source_object = open_file_unique()?;
        let existing_items = File::open("/dev/null")?;
        let descriptor_existing = existing_items.as_raw_fd();
        dispatch_descriptors(&emitter, &[source_object.as_fd()], b"x")?;
        let before = count_references_file(&source_object)?;
        let mut project_data = [0; 8];
        let mut output_result = [Some(OwnedFd::from(existing_items))];

        let outcome = receive_descriptors(&receiver, &mut project_data, &mut output_result)?;

        assert_eq!(
            outcome,
            ResultReception {
                bytes: 1,
                descriptors: 0,
                descriptors_lost: true,
            }
        );
        assert_eq!(project_data[0], b'x');
        assert_eq!(
            output_result[0].as_ref().map(AsRawFd::as_raw_fd),
            Some(descriptor_existing)
        );
        assert_eq!(count_references_file(&source_object)?, before);
        Ok(())
    }

    #[test]
    fn reports_eagain_when_no_data_is_available() -> Result<(), Box<dyn Error>> {
        let (receiver, _emitter) = open_pair(SocketType::STREAM)?;
        let mut project_data = [0; 8];
        let mut output_result: [Option<OwnedFd>; 1] = [None];

        assert_eq!(
            receive_descriptors(&receiver, &mut project_data, &mut output_result),
            Err(ErrorReception::Platform(Errno::AGAIN))
        );
        assert!(output_result[0].is_none());
        Ok(())
    }

    #[test]
    fn closes_received_descriptors_on_truncated_data() -> Result<(), Box<dyn Error>> {
        let (receiver, emitter) = open_pair(SocketType::DGRAM)?;
        let source_object = open_file_unique()?;
        dispatch_descriptors(&emitter, &[source_object.as_fd()], b"mensaje largo")?;
        let before = count_references_file(&source_object)?;
        let mut project_data = [0; 1];
        let mut output_result: [Option<OwnedFd>; 1] = [None];

        assert_eq!(
            receive_descriptors(&receiver, &mut project_data, &mut output_result),
            Err(ErrorReception::DataTruncated)
        );
        assert!(output_result[0].is_none());
        assert_eq!(count_references_file(&source_object)?, before);
        Ok(())
    }
}
