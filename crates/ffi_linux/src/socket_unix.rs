//! Non-blocking unix socket client connection.

use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::path::Path;
use std::time::{Duration, Instant};

use rustix::io::Errno;
use rustix::net::sockopt::socket_error;
use rustix::net::{AddressFamily, SocketAddrUnix, SocketFlags, SocketType, connect, socket_with};

/// Wait between retries of a connection rejected by a full queue: starts short and doubles.
const WAIT_INITIAL: Duration = Duration::from_micros(200);
const WAIT_MAXIMUM: Duration = Duration::from_millis(10);

/// Unix socket with `close-on-exec` and non-blocking operations.
pub struct SocketUnix {
    descriptor: OwnedFd,
    connection_in_progress: bool,
}

impl SocketUnix {
    /// Opens a socket and starts the connection to a filesystem path.
    ///
    /// If the server has its connection queue full, the kernel responds `EAGAIN`; it is retried
    /// with short waits until `upper_bound`, an absolute instant. The connection may remain in progress.
    /// After the socket is ready for writing, it is checked with
    /// [`confirm_connection`](Self::confirm_connection).
    ///
    /// # Errors
    /// Returns the system error if the socket cannot be created or the connection cannot start, and
    /// `ETIMEDOUT` if the queue stayed full when `upper_bound` expired.
    pub fn establish_connection(
        socket_path: &Path,
        upper_bound: Instant,
    ) -> rustix::io::Result<Self> {
        let direction_value = SocketAddrUnix::new(socket_path)?;
        Self::connect_direction(&direction_value, upper_bound)
    }

    /// Opens a socket and starts the connection to a Linux abstract name.
    ///
    /// The name does not include the leading null byte; it creates no files. It retries `EAGAIN`
    /// until `upper_bound`, as [`establish_connection`](Self::establish_connection) does, and the connection may remain in
    /// progress: it is completed with [`confirm_connection`](Self::confirm_connection).
    ///
    /// # Errors
    /// Returns the system error if the name exceeds the limit or the connection fails, and
    /// `ETIMEDOUT` if the queue stayed full when `upper_bound` expired.
    pub fn connect_abstract(object_name: &[u8], upper_bound: Instant) -> rustix::io::Result<Self> {
        let direction_value = SocketAddrUnix::new_abstract_name(object_name)?;
        Self::connect_direction(&direction_value, upper_bound)
    }

    fn connect_direction(
        direction_value: &SocketAddrUnix,
        upper_bound: Instant,
    ) -> rustix::io::Result<Self> {
        Self::connect_noticing(direction_value, upper_bound, Instant::now, || {})
    }

    /// Connects with the clock given, and tells each rejection before waiting for the next attempt.
    fn connect_noticing(
        direction_value: &SocketAddrUnix,
        upper_bound: Instant,
        now: impl Fn() -> Instant,
        mut rejected: impl FnMut(),
    ) -> rustix::io::Result<Self> {
        let descriptor = socket_with(
            AddressFamily::UNIX,
            SocketType::STREAM,
            SocketFlags::CLOEXEC | SocketFlags::NONBLOCK,
            None,
        )?;

        let mut wait_period = WAIT_INITIAL;
        // a connection made once the time is over would take a place that nobody waits for
        if now() >= upper_bound {
            return Err(Errno::TIMEDOUT);
        }
        let connection_in_progress = loop {
            match connect(&descriptor, direction_value) {
                Ok(()) => break false,
                Err(Errno::INPROGRESS) => break true,
                // Connection queue full: the same socket serves to retry.
                Err(Errno::AGAIN | Errno::INTR) => {
                    let remaining = upper_bound.saturating_duration_since(now());
                    if remaining.is_zero() {
                        return Err(Errno::TIMEDOUT);
                    }
                    rejected();
                    std::thread::sleep(wait_period.min(remaining));
                    // a busy computer may wake this thread much later
                    if now() >= upper_bound {
                        return Err(Errno::TIMEDOUT);
                    }
                    wait_period = wait_period.saturating_mul(2).min(WAIT_MAXIMUM);
                }
                Err(error) => return Err(error),
            }
        };

        Ok(Self {
            descriptor,
            connection_in_progress,
        })
    }

    /// Returns whether the connection has already completed.
    #[must_use]
    pub const fn is_connected(&self) -> bool {
        !self.connection_in_progress
    }

    /// Queries `SO_ERROR` after receiving write availability.
    ///
    /// Returns `false` if the kernel still reports the connection as in progress.
    ///
    /// # Errors
    /// Returns the `getsockopt` error or the connection error stored in `SO_ERROR`.
    pub fn confirm_connection(&mut self) -> rustix::io::Result<bool> {
        if !self.connection_in_progress {
            return Ok(true);
        }

        match socket_error(&self.descriptor)? {
            Ok(()) => {
                self.connection_in_progress = false;
                Ok(true)
            }
            Err(Errno::INPROGRESS) => Ok(false),
            Err(error) => Err(error),
        }
    }

    /// Gives the descriptor, which stays non-blocking.
    #[must_use]
    pub fn into_descriptor(self) -> OwnedFd {
        self.descriptor
    }

    /// Lends the descriptor to integrate with `poll`, `epoll` or another consumer.
    #[must_use]
    pub fn as_fd(&self) -> BorrowedFd<'_> {
        self.descriptor.as_fd()
    }
}

#[cfg(all(test, target_os = "linux"))]
mod test_suite {
    use std::error::Error;
    use std::os::unix::net::UnixListener;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{Duration, Instant};

    use rustix::fs::{OFlags, fcntl_getfl};
    use rustix::io::{FdFlags, fcntl_getfd};
    use rustix::net::{
        AddressFamily, SocketAddrUnix, SocketFlags, SocketType, accept, bind, listen, socket_with,
    };

    use super::SocketUnix;

    static COUNTER_PATHS: AtomicU64 = AtomicU64::new(0);

    #[test]
    fn connects_to_local_server_with_required_flags() -> Result<(), Box<dyn Error>> {
        let socket_path = std::env::temp_dir().join(format!(
            "blindtext-socket-{}-{}.sock",
            std::process::id(),
            COUNTER_PATHS.fetch_add(1, Ordering::Relaxed)
        ));
        let server = UnixListener::bind(&socket_path)?;
        let mut client = SocketUnix::establish_connection(&socket_path, in_a_second())?;

        assert!(fcntl_getfd(client.as_fd())?.contains(FdFlags::CLOEXEC));
        assert!(fcntl_getfl(client.as_fd())?.contains(OFlags::NONBLOCK));

        let (_connection, _) = server.accept()?;
        assert!(client.confirm_connection()?);
        assert!(client.is_connected());

        drop(server);
        std::fs::remove_file(socket_path)?;
        Ok(())
    }

    fn in_a_second() -> Instant {
        Instant::now() + Duration::from_secs(1)
    }

    fn server_with_the_queue_full() -> Result<(UnixListener, std::path::PathBuf), Box<dyn Error>> {
        let socket_path = std::env::temp_dir().join(format!(
            "blindtext-socket-backlog-{}-{}.sock",
            std::process::id(),
            COUNTER_PATHS.fetch_add(1, Ordering::Relaxed)
        ));
        let server = UnixListener::bind(&socket_path)?;
        rustix::net::listen(&server, 0)?;
        Ok((server, socket_path))
    }

    #[test]
    fn full_queue_deadline_expires_with_etimedout() -> Result<(), Box<dyn Error>> {
        let (server, socket_path) = server_with_the_queue_full()?;
        let _first_client = SocketUnix::establish_connection(&socket_path, in_a_second())?;

        let startup_state = Instant::now();
        let deadline = Duration::from_millis(60);
        assert!(matches!(
            SocketUnix::establish_connection(&socket_path, startup_state + deadline),
            Err(rustix::io::Errno::TIMEDOUT)
        ));
        let elapsed_time = startup_state.elapsed();
        assert!(
            elapsed_time >= deadline,
            "no esperó el plazo: {elapsed_time:?}"
        );
        assert!(
            elapsed_time < Duration::from_secs(1),
            "se pasó: {elapsed_time:?}"
        );

        drop(server);
        std::fs::remove_file(socket_path)?;
        Ok(())
    }

    #[test]
    fn retries_eagain_and_connects_when_server_queue_has_space() -> Result<(), Box<dyn Error>> {
        // Regression: before, EAGAIN came out as an immediate error even when the server accepted
        // right away.
        let (server, socket_path) = server_with_the_queue_full()?;
        let _first_client = SocketUnix::establish_connection(&socket_path, in_a_second())?;
        // The queue gets its place back only after the first rejection.
        let mut rejections = 0;
        let mut accepted = Ok(());
        let limit = Instant::now() + Duration::from_secs(5);
        let address = SocketAddrUnix::new(&socket_path)?;
        let mut client = SocketUnix::connect_noticing(&address, limit, Instant::now, || {
            if rejections == 0 {
                accepted = server.accept().map(|_| ());
            }
            rejections += 1;
        })?;
        accepted?;
        assert!(rejections > 0, "the queue was never full");
        let _ = server.accept()?;
        assert!(client.confirm_connection()?);

        std::fs::remove_file(socket_path)?;
        Ok(())
    }

    // A place that comes after the deadline is not taken.
    #[test]
    fn a_late_place_is_not_taken() -> Result<(), Box<dyn Error>> {
        let (server, socket_path) = server_with_the_queue_full()?;
        let _first_client = SocketUnix::establish_connection(&socket_path, in_a_second())?;
        let start = Instant::now();
        let limit = start + Duration::from_millis(50);
        let clock = std::cell::Cell::new(start);
        let address = SocketAddrUnix::new(&socket_path)?;
        let mut accepted = None;
        // whatever this process waits, the time only goes on with the first rejection
        std::thread::sleep(Duration::from_millis(60));
        let late = SocketUnix::connect_noticing(
            &address,
            limit,
            || clock.get(),
            || {
                assert!(accepted.is_none(), "it tried again after the deadline");
                accepted = Some(server.accept().map(|_| ()));
                clock.set(limit);
            },
        );
        assert!(matches!(late, Err(rustix::io::Errno::TIMEDOUT)));
        assert!(matches!(accepted, Some(Ok(()))));
        // neither is it taken and left
        server.set_nonblocking(true)?;
        let waiting = server.accept().map_err(|error| error.kind());
        assert!(matches!(waiting, Err(std::io::ErrorKind::WouldBlock)));
        std::fs::remove_file(socket_path)?;
        Ok(())
    }

    // With the time already over, a free server does not get a connection that nobody waits for.
    #[test]
    fn nothing_is_connected_once_the_time_is_over() -> Result<(), Box<dyn Error>> {
        let socket_path = std::env::temp_dir().join(format!(
            "blindtext-socket-late-{}-{}.sock",
            std::process::id(),
            COUNTER_PATHS.fetch_add(1, Ordering::Relaxed)
        ));
        let server = UnixListener::bind(&socket_path)?;
        server.set_nonblocking(true)?;
        let late = SocketUnix::establish_connection(&socket_path, Instant::now());
        assert!(matches!(late, Err(rustix::io::Errno::TIMEDOUT)));
        let waiting = server.accept().map_err(|error| error.kind());
        assert!(matches!(waiting, Err(std::io::ErrorKind::WouldBlock)));
        std::fs::remove_file(socket_path)?;
        Ok(())
    }

    #[test]
    fn connects_to_abstract_server_with_required_flags() -> Result<(), Box<dyn Error>> {
        let object_name = format!(
            "blindtext-socket-{}-{}",
            std::process::id(),
            COUNTER_PATHS.fetch_add(1, Ordering::Relaxed)
        )
        .into_bytes();
        let server = socket_with(
            AddressFamily::UNIX,
            SocketType::STREAM,
            SocketFlags::CLOEXEC,
            None,
        )?;
        let direction_value = SocketAddrUnix::new_abstract_name(&object_name)?;
        bind(&server, &direction_value)?;
        listen(&server, 1)?;

        let mut client = SocketUnix::connect_abstract(&object_name, in_a_second())?;
        assert!(fcntl_getfd(client.as_fd())?.contains(FdFlags::CLOEXEC));
        assert!(fcntl_getfl(client.as_fd())?.contains(OFlags::NONBLOCK));

        let _connection = accept(&server)?;
        assert!(client.confirm_connection()?);
        assert!(client.is_connected());
        Ok(())
    }
}
