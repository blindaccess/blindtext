//! Follows the seat's keyboard layout with the few Wayland messages that it needs.
//!
//! A compositor sends the layout to every client that asks for the keyboard, even without a
//! window, and sends it again when it changes.

use std::collections::VecDeque;
use std::env;
use std::fs::File;
use std::io;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::os::unix::fs::FileExt;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use ffi_linux::{InterestSocket, MAX_DESCRIPTORS_RECEIVED, SocketUnix};

use super::wire::{Event, Objects, REGISTRY, RELEASE_VERSION, Request, SEAT_VERSION, next_event};

const FIRST_OBJECT: u32 = 3;
const XKB_V1: u32 = 1;
const KEYBOARD_CAPABILITY: u32 = 2;
pub(super) const LAYOUT_LIMIT: usize = 1024 * 1024;
const BUFFER: usize = 64 * 1024;
/// Reads of one turn. What is left is read in the next one, after the keys that wait.
pub(super) const READS_PER_TURN: usize = 16;
pub(super) const DEFAULT_DELAY: Duration = Duration::from_millis(500);

/// The connection with the compositor.
pub(super) struct Seat {
    socket: SocketUnix,
    incoming: Vec<u8>,
    descriptors: VecDeque<OwnedFd>,
    /// The seats that the compositor offers, with their version. The first one is in use.
    offers: Vec<(u32, u32)>,
    objects: Objects,
    next_id: u32,
    layout: Option<Vec<u8>>,
    /// The layout in force is the one of the keyboard in use.
    is_current: bool,
    /// Time before a held key repeats, which is also the time for a second tap.
    pub(super) delay: Duration,
}

impl Seat {
    /// Connects and waits until the compositor has sent its first layout.
    pub(super) fn open(limit: Instant) -> io::Result<Self> {
        let socket = SocketUnix::establish_connection(&socket_path()?, limit)?;
        let mut seat = Self::new(socket);
        seat.complete_connection(limit)?;
        seat.send(&Request::GetRegistry { id: REGISTRY })?;
        while seat.layout.is_none() {
            ffi_linux::wait_socket(seat.descriptor(), InterestSocket::Reading, limit)?;
            seat.attend()?;
        }
        Ok(seat)
    }

    fn new(socket: SocketUnix) -> Self {
        Self {
            socket,
            incoming: Vec::with_capacity(BUFFER),
            descriptors: VecDeque::new(),
            offers: Vec::new(),
            objects: Objects::default(),
            next_id: FIRST_OBJECT,
            layout: None,
            is_current: false,
            delay: DEFAULT_DELAY,
        }
    }

    /// Finishes a connection that the kernel left in progress.
    fn complete_connection(&mut self, limit: Instant) -> io::Result<()> {
        while !self.socket.confirm_connection()? {
            ffi_linux::wait_socket(self.descriptor(), InterestSocket::Writing, limit)?;
        }
        Ok(())
    }

    pub(super) fn descriptor(&self) -> BorrowedFd<'_> {
        self.socket.as_fd()
    }

    /// Whether the compositor has a keyboard for its applications now, with its layout known.
    pub(super) fn has_keyboard(&self) -> bool {
        self.objects.keyboard.is_some() && self.is_current
    }

    /// Notes that the last layout is in force. One that is refused does not count: the keys of a new
    /// keyboard would be read with the layout of the old one.
    pub(super) const fn accept_layout(&mut self) {
        self.is_current = true;
    }

    /// The newest layout, if it changed since the last call.
    pub(super) fn take_layout(&mut self) -> Option<Vec<u8>> {
        self.layout.take()
    }

    /// Reads what is available without waiting, up to the limit of a turn.
    pub(super) fn attend(&mut self) -> io::Result<()> {
        for _ in 0..READS_PER_TURN {
            if !self.receive()? {
                break;
            }
            let mut read = 0;
            while let Some((event, length)) = next_event(&self.incoming[read..], &self.objects)? {
                read += length;
                self.apply(event)?;
            }
            self.incoming.drain(..read);
        }
        Ok(())
    }

    /// Adds one read to the pending bytes; false when nothing was available.
    fn receive(&mut self) -> io::Result<bool> {
        let start = self.incoming.len();
        if start >= BUFFER {
            return Err(io::Error::other("wayland.message_too_long"));
        }
        self.incoming.resize(BUFFER, 0);
        let mut slots = [const { None }; MAX_DESCRIPTORS_RECEIVED];
        let received = ffi_linux::receive_descriptors(
            self.socket.as_fd(),
            &mut self.incoming[start..],
            &mut slots,
        );
        let length = received.as_ref().map_or(0, |result| result.bytes);
        self.incoming.truncate(start + length);
        self.descriptors.extend(slots.into_iter().flatten());
        match received {
            Ok(result) if result.bytes == 0 => Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(result) if result.descriptors_lost => {
                Err(io::Error::other("wayland.descriptors_lost"))
            }
            Ok(_) => Ok(true),
            Err(ffi_linux::ErrorReception::Platform(error)) => {
                let error = io::Error::from(error);
                match error.kind() {
                    io::ErrorKind::WouldBlock => Ok(false),
                    io::ErrorKind::Interrupted => Ok(true),
                    _ => Err(error),
                }
            }
            Err(error @ ffi_linux::ErrorReception::DataTruncated) => Err(io::Error::other(error)),
        }
    }

    /// Reacts to one event.
    fn apply(&mut self, event: Event) -> io::Result<()> {
        match event {
            Event::SeatOffered { name, version } => {
                self.offers.push((name, version.min(SEAT_VERSION)));
                self.bind_first_seat()
            }
            Event::Removed { name } => self.leave_seat(name),
            Event::Deleted { id } => {
                self.objects.forget(id);
                Ok(())
            }
            Event::Capabilities(capabilities) => {
                self.follow_keyboard(capabilities & KEYBOARD_CAPABILITY != 0)
            }
            Event::Layout { format, size } => self.read_layout(format, size),
            Event::OldLayout => self.take_descriptor().map(drop),
            Event::Repeat { delay } => {
                if let Some(delay) = u64::try_from(delay).ok().filter(|delay| *delay > 0) {
                    self.delay = Duration::from_millis(delay);
                }
                Ok(())
            }
            Event::Failed => Err(io::Error::other("wayland.rejected")),
            Event::Other => Ok(()),
        }
    }

    /// Uses the first seat of the offers, if none is in use.
    fn bind_first_seat(&mut self) -> io::Result<()> {
        let Some(&(name, version)) = self.offers.first().filter(|_| self.objects.seat.is_none())
        else {
            return Ok(());
        };
        let id = self.take_id();
        self.objects.seat = Some(id);
        self.send(&Request::BindSeat {
            registry: REGISTRY,
            name,
            version,
            id,
        })
    }

    /// Goes on with another seat if the one in use went away. Its layout comes with its keyboard.
    fn leave_seat(&mut self, name: u32) -> io::Result<()> {
        let in_use = self.offers.first().copied().filter(|offer| offer.0 == name);
        // the keyboard goes before its seat, while the version of both is known
        if in_use.is_some() {
            self.leave_keyboard()?;
        }
        self.offers.retain(|offer| offer.0 != name);
        let Some((_, version)) = in_use else {
            return Ok(());
        };
        if let Some(id) = self.objects.seat.filter(|_| version >= SEAT_VERSION) {
            self.send(&Request::ReleaseSeat { id })?;
        }
        self.objects.retire_seat();
        self.delay = DEFAULT_DELAY;
        self.bind_first_seat()
    }

    /// The number of a new object. They are never used again.
    const fn take_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// Asks for the keyboard each time that the seat gains one.
    fn follow_keyboard(&mut self, available: bool) -> io::Result<()> {
        let Some(seat) = self.objects.seat else {
            return Ok(());
        };
        match (available, self.objects.keyboard) {
            (true, None) => {
                let id = self.take_id();
                self.objects.keyboard = Some(id);
                self.send(&Request::GetKeyboard { seat, id })
            }
            (false, Some(_)) => self.leave_keyboard(),
            _ => Ok(()),
        }
    }

    /// Gives the keyboard in use back. A layout of it that nobody has taken yet says nothing of the next one.
    fn leave_keyboard(&mut self) -> io::Result<()> {
        self.layout = None;
        self.is_current = false;
        let version = self.offers.first().map_or(0, |offer| offer.1);
        match self.objects.keyboard.take() {
            Some(id) if version >= RELEASE_VERSION => self.send(&Request::ReleaseKeyboard { id }),
            _ => Ok(()),
        }
    }

    /// The descriptor that came with a layout, also when it is of a keyboard that is no more.
    fn take_descriptor(&mut self) -> io::Result<OwnedFd> {
        self.descriptors
            .pop_front()
            .ok_or_else(|| io::Error::other("wayland.layout_without_descriptor"))
    }

    /// Copies a layout from the descriptor that came with its event.
    fn read_layout(&mut self, format: u32, size: u32) -> io::Result<()> {
        let descriptor = self.take_descriptor()?;
        let length = usize::try_from(size).unwrap_or(usize::MAX);
        if format != XKB_V1 || length > LAYOUT_LIMIT {
            return Err(io::Error::other("wayland.layout_not_supported"));
        }
        let mut text = vec![0; length];
        File::from(descriptor).read_exact_at(&mut text, 0)?;
        let end = text.iter().position(|byte| *byte == 0);
        text.truncate(end.unwrap_or(length));
        self.layout = Some(text);
        Ok(())
    }

    /// Sends a request; these few bytes always fit in an idle socket.
    fn send(&self, request: &Request) -> io::Result<()> {
        let message = request.encode();
        let sent = ffi_linux::send_bytes(self.socket.as_fd(), &message)?;
        if sent == message.len() {
            Ok(())
        } else {
            Err(io::ErrorKind::WriteZero.into())
        }
    }
}

impl AsFd for Seat {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.descriptor()
    }
}

/// The compositor's socket, as every Wayland client finds it.
fn socket_path() -> io::Result<PathBuf> {
    let display = env::var_os("WAYLAND_DISPLAY").unwrap_or_else(|| "wayland-0".into());
    let display = PathBuf::from(display);
    if display.is_absolute() {
        return Ok(display);
    }
    let folder = env::var_os("XDG_RUNTIME_DIR").ok_or(io::ErrorKind::NotFound)?;
    Ok(PathBuf::from(folder).join(display))
}

#[cfg(all(test, target_os = "linux"))]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use std::io::Write as _;
    use std::os::unix::net::UnixListener;

    use super::*;

    // Give the seat a layout, as the compositor does, and take it out as the monitor does.
    fn bring_layout(seat: &mut Seat, folder: &std::path::Path) {
        send_layout(seat, folder);
        assert_eq!(seat.take_layout().as_deref(), Some(b"text".as_slice()));
    }

    // Give the seat a layout that waits for the end of the turn.
    fn send_layout(seat: &mut Seat, folder: &std::path::Path) {
        let path = folder.join("layout");
        File::create(&path).unwrap().write_all(b"text\0").unwrap();
        let layout = OwnedFd::from(File::open(path).unwrap());
        seat.descriptors.push_back(layout);
        seat.apply(Event::Layout {
            format: XKB_V1,
            size: 5,
        })
        .unwrap();
    }

    // A layout that is read but refused leaves the new keyboard unknown, and the old one as it was.
    #[test]
    fn only_a_layout_in_force_makes_a_new_keyboard_known() {
        let temporary = tempfile::tempdir().unwrap();
        let folder = temporary.path();
        let path = folder.join("socket");
        let _compositor = UnixListener::bind(&path).unwrap();
        let limit = Instant::now() + Duration::from_secs(5);
        let mut seat = Seat::new(SocketUnix::establish_connection(&path, limit).unwrap());
        seat.complete_connection(limit).unwrap();
        for name in [1, 2] {
            seat.apply(Event::SeatOffered { name, version: 4 }).unwrap();
        }
        seat.apply(Event::Capabilities(KEYBOARD_CAPABILITY))
            .unwrap();
        bring_layout(&mut seat, folder);
        assert!(!seat.has_keyboard());
        seat.accept_layout();
        assert!(seat.has_keyboard());
        // another layout of the same keyboard may be refused, and the one of before goes on
        bring_layout(&mut seat, folder);
        assert!(seat.has_keyboard());
        seat.apply(Event::Removed { name: 1 }).unwrap();
        seat.apply(Event::Capabilities(KEYBOARD_CAPABILITY))
            .unwrap();
        bring_layout(&mut seat, folder);
        assert!(!seat.has_keyboard());
        seat.accept_layout();
        assert!(seat.has_keyboard());
        // the keyboard goes and comes in the same turn that brought the layout of the old one
        send_layout(&mut seat, folder);
        for capabilities in [0, KEYBOARD_CAPABILITY] {
            seat.apply(Event::Capabilities(capabilities)).unwrap();
        }
        assert!(seat.take_layout().is_none() && !seat.has_keyboard());
        bring_layout(&mut seat, folder);
        seat.accept_layout();
        assert!(seat.has_keyboard());
    }

    // A seat that goes away is given back with its keyboard, as far as its version lets.
    #[test]
    fn a_seat_that_goes_gives_everything_back() {
        let temporary = tempfile::tempdir().unwrap();
        let path = temporary.path().join("socket");
        let compositor = UnixListener::bind(&path).unwrap();
        let limit = Instant::now() + Duration::from_secs(5);
        let mut seat = Seat::new(SocketUnix::establish_connection(&path, limit).unwrap());
        seat.complete_connection(limit).unwrap();
        let (mut peer, _) = compositor.accept().unwrap();
        peer.set_nonblocking(true).unwrap();
        let mut requests = move || {
            let mut bytes = Vec::new();
            let _ = std::io::Read::read_to_end(&mut peer, &mut bytes);
            bytes
        };
        for (name, version) in [(1, 2), (2, 4), (3, 9)] {
            seat.apply(Event::SeatOffered { name, version }).unwrap();
            seat.apply(Event::Capabilities(KEYBOARD_CAPABILITY))
                .unwrap();
            requests();
            let (own, keyboard) = (seat.objects.seat.unwrap(), seat.objects.keyboard.unwrap());
            seat.apply(Event::Removed { name }).unwrap();
            let mut expected = Vec::new();
            if version >= RELEASE_VERSION {
                expected.extend(Request::ReleaseKeyboard { id: keyboard }.encode());
            }
            if version >= SEAT_VERSION {
                expected.extend(Request::ReleaseSeat { id: own }.encode());
            }
            assert_eq!(requests(), expected, "{version}");
            assert!(seat.objects.seat.is_none() && seat.objects.keyboard.is_none());
        }
    }
}
