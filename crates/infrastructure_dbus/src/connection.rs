//! Client connection to a D-Bus unix address.
//!
//! This adapter opens the non-blocking socket and keeps the expected GUID. Authentication is in
//! `connection_authentication` and message reading in `connection_input`.

use std::ffi::OsStr;
use std::io;
use std::os::fd::BorrowedFd;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::time::Instant;

use thiserror::Error;

use crate::direction_value::{ErrorDirection, TransportUnix, parse_addresses};

/// Errors when interpreting an address or opening the unix socket.
#[derive(Debug, Error)]
pub enum ErrorConnection {
    #[error(transparent)]
    Direction(#[from] ErrorDirection),
    #[error("falló la operación del socket unix: {0}")]
    Platform(#[source] io::Error),
    #[error("la lista de direcciones está vacía")]
    WithoutAddresses,
}

/// Non-blocking unix socket, together with the GUID declared in the address.
pub struct ConnectionUnix {
    socket: ffi_linux::SocketUnix,
    guid_expected: Option<[u8; 16]>,
}

impl ConnectionUnix {
    /// Interprets the address list and starts a unix connection by path or abstract name.
    ///
    /// The list may hold several addresses separated by `;`. They are tried in order: one that does
    /// not parse or does not connect is skipped, and the first that opens the socket wins. `upper_bound`
    /// is an absolute instant shared by all attempts, to retry a full queue. The connection may
    /// still be in progress; once the descriptor is ready for writing, it is completed with
    /// [`confirm_connection`](Self::confirm_connection).
    ///
    /// # Errors
    /// Returns `WithoutAddresses` if the list is empty and, if no address is usable, the error of the
    /// last one tried.
    pub fn establish_connection(
        addresses: &str,
        upper_bound: Instant,
    ) -> Result<Self, ErrorConnection> {
        let mut last_error = ErrorConnection::WithoutAddresses;
        for direction_value in parse_addresses(addresses) {
            let direction_value = match direction_value {
                Ok(direction_value) => direction_value,
                Err(error) => {
                    last_error = error.into();
                    continue;
                }
            };
            let socket = match &direction_value.transport {
                TransportUnix::DirectoryPath(socket_path) => {
                    ffi_linux::SocketUnix::establish_connection(
                        Path::new(OsStr::from_bytes(socket_path)),
                        upper_bound,
                    )
                }
                TransportUnix::Abstract(object_name) => {
                    ffi_linux::SocketUnix::connect_abstract(object_name, upper_bound)
                }
            };
            match socket {
                Ok(socket) => {
                    return Ok(Self {
                        socket,
                        guid_expected: direction_value.guid,
                    });
                }
                Err(error) => {
                    last_error = ErrorConnection::Platform(io::Error::from_raw_os_error(
                        error.raw_os_error(),
                    ));
                    // no address is tried once the time is over
                    if Instant::now() >= upper_bound {
                        break;
                    }
                }
            }
        }
        Err(last_error)
    }

    /// Confirms the connection by querying the socket state with `SO_ERROR`.
    ///
    /// Returns `false` if the kernel still reports that it is in progress.
    ///
    /// # Errors
    /// Returns an error if querying the socket fails or if the connection ended with an error.
    pub fn confirm_connection(&mut self) -> Result<bool, ErrorConnection> {
        self.socket.confirm_connection().map_err(|error| {
            ErrorConnection::Platform(io::Error::from_raw_os_error(error.raw_os_error()))
        })
    }

    /// Indicates whether the socket has completed the connection.
    #[must_use]
    pub const fn is_connected(&self) -> bool {
        self.socket.is_connected()
    }

    /// Optional GUID declared for this end of the bus.
    #[must_use]
    pub const fn guid_expected(&self) -> Option<[u8; 16]> {
        self.guid_expected
    }

    /// Borrowed descriptor, to integrate with `poll` or `epoll`.
    #[must_use]
    pub fn as_fd(&self) -> BorrowedFd<'_> {
        self.socket.as_fd()
    }
}

#[cfg(test)]
mod test_suite {
    use std::error::Error;
    use std::os::unix::net::UnixListener;
    use std::time::{Duration, Instant};

    use super::{ConnectionUnix, ErrorConnection};
    use crate::direction_value::{ErrorDirection, unix_path_address};

    #[test]
    fn connects_escaped_path_and_preserves_guid() -> Result<(), Box<dyn Error>> {
        let folder = tempfile::tempdir()?;
        let socket_path = folder.path().join("a space, 100%.sock");
        let server = UnixListener::bind(&socket_path)?;
        let direction_value = format!(
            "{},guid=00112233445566778899aabbccddeeff",
            unix_path_address(&socket_path)
        );

        let mut client = ConnectionUnix::establish_connection(&direction_value, deadline())?;
        let (_connection, _) = server.accept()?;
        assert!(client.confirm_connection()?);
        assert!(client.is_connected());
        assert_eq!(
            client.guid_expected(),
            Some([
                0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd,
                0xee, 0xff,
            ])
        );
        Ok(())
    }

    fn deadline() -> Instant {
        Instant::now() + Duration::from_secs(1)
    }

    /// Accepts a client that has already connected, and does not wait for one that has not.
    fn accept_now(server: &UnixListener) -> Result<(), Box<dyn Error>> {
        server.set_nonblocking(true)?;
        server.accept().map(|_| ()).map_err(Into::into)
    }

    #[test]
    fn skips_broken_addresses_and_connects_to_first_working_one() -> Result<(), Box<dyn Error>> {
        let folder = tempfile::tempdir()?;
        let path = |name: &str| folder.path().join(name);
        let server = UnixListener::bind(path("first"))?;
        let last = UnixListener::bind(path("last"))?;
        let listing = format!(
            "tcp:host=localhost;{};unix:futura=x,{};{};",
            unix_path_address(&path("missing")),
            unix_path_address(&path("first")).replacen("unix:", "", 1),
            unix_path_address(&path("last"))
        );

        let mut client = ConnectionUnix::establish_connection(&listing, deadline())?;
        accept_now(&server)?;
        assert!(accept_now(&last).is_err());
        assert!(client.confirm_connection()?);
        Ok(())
    }

    #[test]
    fn returns_last_error_when_no_address_is_usable() -> Result<(), Box<dyn Error>> {
        assert!(matches!(
            ConnectionUnix::establish_connection("", deadline()),
            Err(ErrorConnection::WithoutAddresses)
        ));
        assert!(matches!(
            ConnectionUnix::establish_connection("tcp:host=a;unix:runtime=yes", deadline()),
            Err(ErrorConnection::Direction(
                ErrorDirection::OptionNoSupported
            ))
        ));
        // a folder of its own, so nobody can be listening there
        let folder = tempfile::tempdir()?;
        let nonexistent = folder.path().join("none.sock");
        let listing = format!("tcp:host=a;{}", unix_path_address(&nonexistent));
        assert!(matches!(
            ConnectionUnix::establish_connection(&listing, deadline()),
            Err(ErrorConnection::Platform(_))
        ));
        Ok(())
    }
}
