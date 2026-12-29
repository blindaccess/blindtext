//! Sending bytes with unix descriptors via `SCM_RIGHTS`.

use std::mem::MaybeUninit;
use std::os::fd::{AsFd, BorrowedFd};

use rustix::io::{Errno, IoSlice};
use rustix::net::{SendAncillaryBuffer, SendAncillaryMessage, SendFlags, sendmsg};

/// Maximum number of descriptors in a single send: the kernel's `SCM_MAX_FD`. This crate's receiver
/// supports fewer, on purpose, and discards any message carrying more.
pub const MAX_DESCRIPTORS_SENT: usize = 253;

const SIZE_CONTROL: usize = rustix::cmsg_space!(ScmRights(MAX_DESCRIPTORS_SENT));

/// Sends bytes and, together with them, the requested descriptors, without allocating memory.
///
/// The descriptors travel attached to the first byte of `project_data`, as the receiver expects. The
/// control area lives on the stack and admits up to [`MAX_DESCRIPTORS_SENT`] descriptors. It
/// does not deliver `SIGPIPE` if the peer closed. It may send fewer bytes than received; the
/// descriptors have already left in that first send, and the caller must not repeat them for the
/// rest of the bytes.
///
/// # Errors
/// Returns `EAGAIN` if the non-blocking socket does not accept data, `EMSGSIZE` if there are more
/// descriptors than the maximum, `EINVAL` if there are no bytes accompanying them, and other system
/// errors.
pub fn send_with_descriptors<Fd: AsFd>(
    socket: Fd,
    project_data: &[u8],
    descriptors: &[BorrowedFd<'_>],
) -> rustix::io::Result<usize> {
    if descriptors.len() > MAX_DESCRIPTORS_SENT {
        return Err(Errno::MSGSIZE);
    }
    if !descriptors.is_empty() && project_data.is_empty() {
        return Err(Errno::INVAL);
    }
    let mut space = [MaybeUninit::<u8>::uninit(); SIZE_CONTROL];
    let mut control = SendAncillaryBuffer::new(&mut space);
    if !descriptors.is_empty() && !control.push(SendAncillaryMessage::ScmRights(descriptors)) {
        return Err(Errno::NOBUFS);
    }
    let segment_collection = [IoSlice::new(project_data)];
    sendmsg(
        socket,
        &segment_collection,
        &mut control,
        SendFlags::NOSIGNAL,
    )
}

#[cfg(test)]
mod test_suite {
    use std::error::Error;
    use std::fs::File;
    use std::os::fd::{AsFd, OwnedFd};

    use rustix::io::Errno;
    use rustix::net::{AddressFamily, SocketFlags, SocketType, socketpair};

    use super::MAX_DESCRIPTORS_SENT;
    use super::send_with_descriptors;
    use crate::receive_descriptors;

    fn couple() -> rustix::io::Result<(OwnedFd, OwnedFd)> {
        socketpair(
            AddressFamily::UNIX,
            SocketType::STREAM,
            SocketFlags::NONBLOCK,
            None,
        )
    }

    #[test]
    fn send_bytes_and_receive_descriptors() -> Result<(), Box<dyn Error>> {
        let (receiver, emitter) = couple()?;
        let file_item = File::open("/dev/null")?;
        assert_eq!(
            send_with_descriptors(&emitter, b"hola", &[file_item.as_fd()])?,
            4
        );

        let mut project_data = [0; 8];
        let mut output_result: [Option<OwnedFd>; 1] = [None];
        let outcome = receive_descriptors(&receiver, &mut project_data, &mut output_result)?;
        assert_eq!(outcome.bytes, 4);
        assert_eq!(outcome.descriptors, 1);
        assert!(!outcome.descriptors_lost);
        assert_eq!(&project_data[..4], b"hola");
        assert!(output_result[0].is_some());
        Ok(())
    }

    #[test]
    fn without_descriptors_uses_regular_send() -> Result<(), Box<dyn Error>> {
        let (receiver, emitter) = couple()?;
        assert_eq!(send_with_descriptors(&emitter, b"xy", &[])?, 2);
        let mut project_data = [0; 8];
        let mut output_result: [Option<OwnedFd>; 0] = [];
        let outcome = receive_descriptors(&receiver, &mut project_data, &mut output_result)?;
        assert_eq!((outcome.bytes, outcome.descriptors), (2, 0));
        Ok(())
    }

    #[test]
    fn rejects_excess_descriptors_and_descriptors_without_bytes() -> Result<(), Box<dyn Error>> {
        let (_receiver, emitter) = couple()?;
        let file_item = File::open("/dev/null")?;
        let numerous: [std::os::fd::BorrowedFd<'_>; MAX_DESCRIPTORS_SENT + 1] =
            std::array::from_fn(|_| file_item.as_fd());
        assert_eq!(
            send_with_descriptors(&emitter, b"x", &numerous),
            Err(Errno::MSGSIZE)
        );
        assert_eq!(
            send_with_descriptors(&emitter, b"", &[file_item.as_fd()]),
            Err(Errno::INVAL)
        );
        Ok(())
    }
}
