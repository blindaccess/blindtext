//! Socket operations without blocking or auxiliary allocations.

use std::os::fd::AsFd;
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::io::Errno;
use rustix::net::{RecvFlags, SendFlags, recv, send};

/// Read or write interest, to wait for socket availability.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum InterestSocket {
    /// There is data to read, or the peer closed the connection.
    Reading,
    /// There is space to write, or the peer closed the connection.
    Writing,
    /// Any of the two.
    Both,
}

/// Sends bytes without allowing a closed peer to deliver `SIGPIPE` to the process.
///
/// May send fewer bytes than received in `project_data`; the caller keeps the rest.
///
/// # Errors
/// Returns `EAGAIN` if the non-blocking socket cannot accept data, and other system errors.
pub fn send_bytes<Fd: AsFd>(socket: Fd, project_data: &[u8]) -> rustix::io::Result<usize> {
    send(socket, project_data, SendFlags::NOSIGNAL)
}

/// Bytes that have arrived at this end of a stream socket and nobody has read.
///
/// # Errors
/// System errors of the query.
pub fn bytes_queued<Fd: AsFd>(socket: Fd) -> rustix::io::Result<u64> {
    rustix::io::ioctl_fionread(socket)
}

/// Receives bytes into the caller's buffer, without allocating memory.
///
/// Returns zero when the peer closed the connection. A call with an empty buffer may return zero
/// even though the peer remains connected.
///
/// # Errors
/// Returns `EAGAIN` if the non-blocking socket has no data, and other system errors.
pub fn receive_bytes<Fd: AsFd>(socket: Fd, project_data: &mut [u8]) -> rustix::io::Result<usize> {
    recv(socket, project_data, RecvFlags::empty()).map(|(_, quantity)| quantity)
}

/// Waits for availability up to an absolute monotonic clock limit.
///
/// `POLLHUP` and `POLLERR` count as availability, so the caller can read the close or query the
/// socket error. Any `poll` event wakes the caller. The limit is recalculated after each `EINTR`.
///
/// # Errors
/// Returns `ETIMEDOUT` when `upper_bound` expires, `EBADF` for `POLLNVAL`, and any other `poll` error
/// that is not `EINTR`.
pub fn wait_socket<Fd: AsFd>(
    descriptor: Fd,
    interest: InterestSocket,
    upper_bound: Instant,
) -> rustix::io::Result<()> {
    let events_requested = match interest {
        InterestSocket::Reading => PollFlags::IN,
        InterestSocket::Writing => PollFlags::OUT,
        InterestSocket::Both => PollFlags::IN | PollFlags::OUT,
    };

    loop {
        let remaining = upper_bound.saturating_duration_since(Instant::now());
        let time_elapsed = a_timespec(remaining);
        let mut descriptors = [PollFd::new(&descriptor, events_requested)];

        match poll(&mut descriptors, Some(&time_elapsed)) {
            Ok(0) => return Err(Errno::TIMEDOUT),
            Ok(_) => {
                let events = descriptors[0].revents();
                if events.contains(PollFlags::NVAL) {
                    return Err(Errno::BADF);
                }
                if !events.is_empty() {
                    return Ok(());
                }
            }
            Err(Errno::INTR) => {}
            Err(error) => return Err(error),
        }
    }
}

fn a_timespec(duration: Duration) -> Timespec {
    let seconds = i64::try_from(duration.as_secs()).unwrap_or(i64::MAX);
    let nanoseconds = if seconds == i64::MAX {
        0
    } else {
        i64::from(duration.subsec_nanos())
    };
    Timespec {
        tv_sec: seconds,
        tv_nsec: nanoseconds,
    }
}

#[cfg(test)]
mod test_suite {
    use std::time::{Duration, Instant};

    use rustix::io::Errno;
    use rustix::net::{AddressFamily, SocketFlags, SocketType, socketpair};

    use super::{InterestSocket, receive_bytes, send_bytes, wait_socket};

    fn pair_no_blocking() -> rustix::io::Result<(rustix::fd::OwnedFd, rustix::fd::OwnedFd)> {
        socketpair(
            AddressFamily::UNIX,
            SocketType::STREAM,
            SocketFlags::NONBLOCK,
            None,
        )
    }

    #[test]
    fn sends_waits_and_receives_bytes() -> rustix::io::Result<()> {
        let (reader, output_writer) = pair_no_blocking()?;
        assert_eq!(send_bytes(&output_writer, b"hola")?, 4);
        wait_socket(
            &reader,
            InterestSocket::Reading,
            Instant::now() + Duration::from_secs(1),
        )?;

        let mut project_data = [0; 8];
        assert_eq!(receive_bytes(&reader, &mut project_data)?, 4);
        assert_eq!(&project_data[..4], b"hola");
        Ok(())
    }

    #[test]
    fn reports_timeout_when_no_data_arrives() -> rustix::io::Result<()> {
        let (reader, _writer) = pair_no_blocking()?;
        let outcome = wait_socket(&reader, InterestSocket::Reading, Instant::now());

        assert_eq!(outcome, Err(Errno::TIMEDOUT));
        Ok(())
    }

    #[test]
    fn peer_close_wakes_blocked_read() -> rustix::io::Result<()> {
        let (reader, output_writer) = pair_no_blocking()?;
        drop(output_writer);

        wait_socket(
            &reader,
            InterestSocket::Reading,
            Instant::now() + Duration::from_secs(1),
        )?;
        let mut project_data = [0; 1];
        assert_eq!(receive_bytes(&reader, &mut project_data)?, 0);
        Ok(())
    }

    #[test]
    fn closed_peer_returns_error_without_sigpipe() -> rustix::io::Result<()> {
        let (output_writer, reader) = pair_no_blocking()?;
        drop(reader);

        assert_eq!(send_bytes(&output_writer, b"x"), Err(Errno::PIPE));
        Ok(())
    }
}
