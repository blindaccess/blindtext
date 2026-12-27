//! Send lifecycle datagrams directly to the user service manager.

use std::ffi::OsStr;
use std::io;
use std::os::linux::net::SocketAddrExt as _;
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::net::{SocketAddr, UnixDatagram};
use std::time::{Duration, Instant};

// Track the watchdog deadline while the reader is ready.
pub struct SystemdNotify {
    socket: UnixDatagram,
    watchdog: Option<Duration>,
    next_watchdog: Option<Instant>,
}

impl SystemdNotify {
    /// Open the notification socket when launched by a service manager.
    ///
    /// # Errors
    /// Returns address and socket errors.
    pub fn connect() -> io::Result<Option<Self>> {
        let Some(address) = std::env::var_os("NOTIFY_SOCKET") else {
            return Ok(None);
        };
        let socket = UnixDatagram::unbound()?;
        socket.set_nonblocking(true)?;
        socket.connect_addr(&notify_address(&address)?)?;
        let watchdog = watchdog_interval(
            std::env::var("WATCHDOG_PID").ok().as_deref(),
            std::env::var("WATCHDOG_USEC").ok().as_deref(),
            std::process::id(),
        );
        Ok(Some(Self {
            socket,
            watchdog,
            next_watchdog: None,
        }))
    }

    /// Report readiness after the bus and audio are ready.
    ///
    /// # Errors
    /// Returns a socket error if the notification cannot be sent.
    pub fn ready(&mut self) -> io::Result<()> {
        self.send(b"READY=1")?;
        self.heartbeat(Instant::now())
    }

    /// Refresh the watchdog from the reader loop while it makes progress.
    ///
    /// # Errors
    /// Returns a socket error if the notification cannot be sent.
    pub fn tick(&mut self) -> io::Result<()> {
        if let Some(deadline) = self.next_watchdog {
            let now = Instant::now();
            if now >= deadline {
                self.heartbeat(now)?;
            }
        }
        Ok(())
    }

    /// Report when configuration reload begins.
    ///
    /// # Errors
    /// Returns a socket error if the notification cannot be sent.
    pub fn reloading(&mut self) -> io::Result<()> {
        self.heartbeat(Instant::now())?;
        self.send(
            format!(
                "RELOADING=1\nMONOTONIC_USEC={}",
                ffi_linux::monotonic_micros()
            )
            .as_bytes(),
        )
    }

    /// Report intentional shutdown before releasing reader resources.
    ///
    /// # Errors
    /// Returns a socket error if the notification cannot be sent.
    pub fn stopping(&self) -> io::Result<()> {
        self.send(b"STOPPING=1")
    }

    // Send a heartbeat and schedule the next one at half the manager's interval.
    fn heartbeat(&mut self, now: Instant) -> io::Result<()> {
        if let Some(interval) = self.watchdog {
            self.send(b"WATCHDOG=1")?;
            self.next_watchdog = Some(now + interval);
        }
        Ok(())
    }

    // Send one complete datagram without blocking the reader loop.
    fn send(&self, status: &[u8]) -> io::Result<()> {
        if self.socket.send(status)? == status.len() {
            Ok(())
        } else {
            Err(io::ErrorKind::WriteZero.into())
        }
    }
}

// Decode the filesystem or abstract socket address supplied by systemd.
fn notify_address(address: &OsStr) -> io::Result<SocketAddr> {
    match address.as_bytes() {
        [b'/', ..] => SocketAddr::from_pathname(address),
        [b'@', name @ ..] if !name.is_empty() => SocketAddr::from_abstract_name(name),
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid notify socket",
        )),
    }
}

// Ignore a disabled watchdog or one assigned to another process.
fn watchdog_interval(owner: Option<&str>, timeout: Option<&str>, pid: u32) -> Option<Duration> {
    if let Some(owner) = owner
        && owner.parse::<u32>().ok() != Some(pid)
    {
        return None;
    }
    let micros = timeout?.parse::<u64>().ok()?;
    (micros > 0).then(|| Duration::from_micros(micros) / 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Check the messages on a Unix datagram socket in lifecycle order.
    #[test]
    fn reports_service_lifecycle() -> io::Result<()> {
        let (socket, receiver) = UnixDatagram::pair()?;
        receiver.set_read_timeout(Some(Duration::from_secs(1)))?;
        let mut manager = SystemdNotify {
            socket,
            watchdog: watchdog_interval(Some("42"), Some("10000000"), 42),
            next_watchdog: None,
        };
        manager.ready()?;
        manager.reloading()?;
        manager.ready()?;
        manager.stopping()?;
        let mut buffer = [0; 128];
        for prefix in [
            "READY=1",
            "WATCHDOG=1",
            "WATCHDOG=1",
            "RELOADING=1\nMONOTONIC_USEC=",
            "READY=1",
            "WATCHDOG=1",
            "STOPPING=1",
        ] {
            let bytes = receiver.recv(&mut buffer)?;
            assert!(buffer[..bytes].starts_with(prefix.as_bytes()));
        }
        Ok(())
    }

    // Check both address types and reject unsupported input.
    #[test]
    fn accepts_systemd_socket_addresses() -> io::Result<()> {
        let abstract_socket = notify_address(OsStr::new("@manager"))?;
        assert_eq!(
            abstract_socket.as_abstract_name(),
            Some(b"manager".as_slice())
        );
        let path_socket = notify_address(OsStr::new("/tmp/manager"))?;
        assert_eq!(
            path_socket.as_pathname(),
            Some(std::path::Path::new("/tmp/manager"))
        );
        assert!(notify_address(OsStr::new("manager")).is_err());
        assert!(notify_address(OsStr::new("@")).is_err());
        Ok(())
    }
}
