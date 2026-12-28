//! A small X11 client that only watches for changes of the keyboard layout.

use std::env;
use std::ffi::{OsStr, OsString};
use std::io::{self, Read, Write};
use std::os::fd::{AsFd, BorrowedFd};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use ffi_linux::{InterestSocket, SocketUnix, wait_socket};

use super::refresh::Refresh;
use super::seat::{LAYOUT_LIMIT, READS_PER_TURN};

mod group;
use group::GroupEvents;

/// Part of every X11 installation of Debian; it writes the whole layout as text.
const READER: &str = "/usr/bin/xkbcomp";
/// Ends the reader if the server does not answer. This process starts its children with the
/// other termination signals blocked, so only `KILL` works.
const LIMITER: [&str; 3] = ["/usr/bin/timeout", "-s", "KILL"];
/// Time for the server to give its layout again after a change, with the pause before each attempt.
const REREADS: [(Duration, Duration); 4] = [
    (Duration::ZERO, Duration::from_secs(2)),
    (Duration::from_secs(1), Duration::from_secs(5)),
    (Duration::from_secs(5), Duration::from_secs(10)),
    (Duration::from_secs(30), Duration::from_secs(20)),
];

const COOKIE_NAME: &[u8] = b"MIT-MAGIC-COOKIE-1";
const COOKIE_FILE_LIMIT: u64 = 64 * 1024;
const COOKIE_ATTEMPTS: usize = 8;

/// Every event, error and short reply has this size.
const MESSAGE: usize = 32;
const PROPERTY_NOTIFY: u8 = 28;
const MAPPING_NOTIFY: u8 = 34;
/// The property that tools such as `setxkbmap` write after changing the layout.
const LAYOUT_PROPERTY: &[u8] = b"_XKB_RULES_NAMES";

/// The connection with the server and its newest layout.
pub(super) struct X11Display {
    name: OsString,
    stream: UnixStream,
    property: u32,
    groups: Option<GroupEvents>,
    /// The group in use, if the reader does not know it yet.
    group: Option<u32>,
    partial: Vec<u8>,
    layout: Option<Vec<u8>>,
    refresh: Refresh,
}

impl X11Display {
    /// Connects to the server named by `DISPLAY` and reads its layout.
    pub(super) fn open(limit: Instant) -> io::Result<Self> {
        let name = env::var_os("DISPLAY").ok_or(io::ErrorKind::NotFound)?;
        let number = display_number(&name).ok_or(io::ErrorKind::InvalidInput)?;
        let (stream, watched) = connect(&number, limit)?;
        // The layout is read after the subscription, so no change falls between both.
        let layout = read_layout(&name, limit.saturating_duration_since(Instant::now()))?;
        Ok(Self {
            name,
            stream,
            property: watched.property,
            group: watched.groups.as_ref().map(|groups| groups.first),
            groups: watched.groups,
            partial: Vec::with_capacity(MESSAGE),
            layout: Some(layout),
            refresh: Refresh::new()?,
        })
    }

    /// What tells that the layout was read again.
    pub(super) fn layout_descriptor(&self) -> BorrowedFd<'_> {
        self.refresh.descriptor()
    }

    /// Takes the layout that was read. Without an answer the previous one stays in force, also while
    /// one that changed meanwhile is read again.
    pub(super) fn attend_layout(&mut self) {
        match self.refresh.finish() {
            Some((_, true)) => self.read_layout_again(),
            Some((Ok(layout), false)) => self.layout = Some(layout),
            Some((Err(_), false)) | None => {}
        }
    }

    fn read_layout_again(&mut self) {
        let name = self.name.clone();
        self.refresh
            .start(move || read_with_patience(&REREADS, |limit| read_layout(&name, limit)));
    }

    /// The connection to watch.
    pub(super) fn descriptor(&self) -> BorrowedFd<'_> {
        self.stream.as_fd()
    }

    /// The newest layout, if it changed since the last call.
    pub(super) fn take_layout(&mut self) -> Option<Vec<u8>> {
        self.layout.take()
    }

    /// The group in use, if it changed since the last call.
    pub(super) const fn take_group(&mut self) -> Option<u32> {
        self.group.take()
    }

    /// Reads the waiting events, up to the limit of a turn, and asks for a layout that changed.
    pub(super) fn attend(&mut self) -> io::Result<()> {
        let mut changed = false;
        let mut block = [0; 1024];
        for _ in 0..READS_PER_TURN {
            match self.stream.read(&mut block) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(length) => {
                    self.partial.extend_from_slice(&block[..length]);
                    let (is_other, group) =
                        take_changes(&mut self.partial, self.property, self.groups.as_ref());
                    changed |= is_other;
                    self.group = group.or(self.group);
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        if changed {
            self.read_layout_again();
        }
        Ok(())
    }
}

/// Takes the complete messages. Says whether one of them announces another layout, and the last
/// group that they tell.
fn take_changes(
    partial: &mut Vec<u8>,
    property: u32,
    groups: Option<&GroupEvents>,
) -> (bool, Option<u32>) {
    let complete = partial.len() - partial.len() % MESSAGE;
    let messages = partial.drain(..complete);
    let (mut is_other, mut group) = (false, None);
    for message in messages.as_slice().as_chunks::<MESSAGE>().0 {
        is_other |= match message[0] & 0x7F {
            MAPPING_NOTIFY => true,
            PROPERTY_NOTIFY => word(message, 8) == Some(property),
            _ => false,
        };
        group = groups.and_then(|groups| groups.read(message)).or(group);
    }
    (is_other, group)
}

/// Gives the number of a local display such as `:0` or `unix:1.0`.
fn display_number(name: &OsStr) -> Option<String> {
    let (host, rest) = name.to_str()?.rsplit_once(':')?;
    let number = rest.split('.').next()?;
    let local = matches!(host, "" | "unix");
    let valid = !number.is_empty() && number.len() <= 5;
    (local && valid && number.bytes().all(|byte| byte.is_ascii_digit())).then(|| number.to_owned())
}

/// Tries the cookies of the display, and subscribes to the changes of the layout.
fn connect(number: &str, limit: Instant) -> io::Result<(UnixStream, Watched)> {
    let path = PathBuf::from(format!("/tmp/.X11-unix/X{number}"));
    let mut last = io::Error::from(io::ErrorKind::PermissionDenied);
    for cookie in cookies(&read_cookie_file(), number.as_bytes()) {
        let mut stream = open_stream(&path, limit)?;
        match subscribe(&mut stream, &cookie) {
            Ok(watched) => return Ok((stream.stream, watched)),
            Err(error) => last = error,
        }
    }
    Err(last)
}

/// Connects without waiting more than the limit, also when the server has a full queue.
fn open_stream(path: &Path, limit: Instant) -> io::Result<LimitedStream> {
    let mut socket = SocketUnix::establish_connection(path, limit)?;
    while !socket.confirm_connection()? {
        wait_socket(socket.as_fd(), InterestSocket::Writing, limit)?;
    }
    let stream = UnixStream::from(socket.into_descriptor());
    Ok(LimitedStream { stream, limit })
}

/// A stream whose reads and writes all together end before one limit.
struct LimitedStream {
    stream: UnixStream,
    limit: Instant,
}

impl Read for LimitedStream {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        wait_socket(&self.stream, InterestSocket::Reading, self.limit)?;
        self.stream.read(bytes)
    }
}

impl Write for LimitedStream {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        wait_socket(&self.stream, InterestSocket::Writing, self.limit)?;
        self.stream.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// What the server will tell from now on.
#[derive(Debug, PartialEq, Eq)]
struct Watched {
    property: u32,
    groups: Option<GroupEvents>,
}

/// Reads the cookies of the user; a server without them accepts an empty one.
fn read_cookie_file() -> Vec<u8> {
    let path = env::var_os("XAUTHORITY")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".Xauthority")));
    let mut content = Vec::new();
    if let Some(file) = path.and_then(|path| ffi_linux::open_regular(&path).ok()) {
        let _ = file.take(COOKIE_FILE_LIMIT).read_to_end(&mut content);
    }
    content
}

/// Finds the cookies of a display, and ends with an empty one.
fn cookies(mut content: &[u8], number: &[u8]) -> Vec<Vec<u8>> {
    let mut found = Vec::new();
    while let Some((display, name, data)) = next_cookie(&mut content) {
        let matches = display.is_empty() || display == number;
        if matches && name == COOKIE_NAME && found.len() < COOKIE_ATTEMPTS {
            found.push(data.to_vec());
        }
    }
    found.push(Vec::new());
    found
}

/// Reads one entry: family, address, display, name and data.
fn next_cookie<'a>(content: &mut &'a [u8]) -> Option<(&'a [u8], &'a [u8], &'a [u8])> {
    let (_family, rest) = content.split_at_checked(2)?;
    *content = rest;
    let mut field = || {
        let (length, rest) = content.split_at_checked(2)?;
        let length = usize::from(u16::from_be_bytes([length[0], length[1]]));
        let (value, rest) = rest.split_at_checked(length)?;
        *content = rest;
        Some(value)
    };
    let _address = field()?;
    Some((field()?, field()?, field()?))
}

/// Opens the session, asks for the property's number and for its changes, and for the group.
fn subscribe(stream: &mut (impl Read + Write), cookie: &[u8]) -> io::Result<Watched> {
    let name = if cookie.is_empty() { b"" } else { COOKIE_NAME };
    let mut setup = vec![b'l', 0, 11, 0, 0, 0];
    push_length(&mut setup, name.len());
    push_length(&mut setup, cookie.len());
    setup.extend_from_slice(&[0, 0]);
    push_padded(&mut setup, name);
    push_padded(&mut setup, cookie);
    stream.write_all(&setup)?;

    let mut header = [0; 8];
    stream.read_exact(&mut header)?;
    let mut body = vec![0; usize::from(u16::from_le_bytes([header[6], header[7]])) * 4];
    stream.read_exact(&mut body)?;
    let root = (header[0] == 1)
        .then(|| root_window(&body))
        .flatten()
        .ok_or(io::ErrorKind::PermissionDenied)?;

    let property = watch_property(stream, root)?;
    let groups = group::subscribe(stream)?;
    Ok(Watched { property, groups })
}

/// Asks for the changes of the property of the layout, and gives its number.
fn watch_property(stream: &mut (impl Read + Write), root: u32) -> io::Result<u32> {
    // InternAtom, and then ChangeWindowAttributes with the mask of property changes.
    let mut requests = vec![16, 0, 6, 0];
    push_length(&mut requests, LAYOUT_PROPERTY.len());
    requests.extend_from_slice(&[0, 0]);
    push_padded(&mut requests, LAYOUT_PROPERTY);
    requests.extend_from_slice(&[2, 0, 4, 0]);
    for value in [root, 1 << 11, 1 << 22] {
        requests.extend_from_slice(&u32::to_le_bytes(value));
    }
    stream.write_all(&requests)?;
    let atom = read_reply(stream)?.and_then(|reply| word(&reply, 8));
    atom.filter(|atom| *atom != 0)
        .ok_or_else(|| io::Error::other("x11.property"))
}

/// Waits for a short reply and skips earlier events. A request that failed has none.
fn read_reply(stream: &mut impl Read) -> io::Result<Option<[u8; MESSAGE]>> {
    let mut message = [0; MESSAGE];
    for _ in 0..64 {
        stream.read_exact(&mut message)?;
        match message[0] {
            1 => return Ok(Some(message)),
            0 => return Ok(None),
            _ => {}
        }
    }
    Err(io::Error::other("x11.too_many_events"))
}

/// Finds the root window of the first screen in the server's answer.
fn root_window(body: &[u8]) -> Option<u32> {
    let vendor = usize::from(u16::from_le_bytes([*body.get(16)?, *body.get(17)?]));
    let formats = usize::from(*body.get(21)?);
    word(body, 32 + vendor.next_multiple_of(4) + formats * 8)
}

/// Reads a little-endian number.
fn word(bytes: &[u8], start: usize) -> Option<u32> {
    let value = bytes.get(start..start.checked_add(4)?)?;
    Some(u32::from_le_bytes(value.try_into().ok()?))
}

/// Adds a length of 16 bits; every caller passes a short text.
fn push_length(message: &mut Vec<u8>, length: usize) {
    message.extend_from_slice(&u16::try_from(length).unwrap_or(u16::MAX).to_le_bytes());
}

/// Adds a text and fills up to four bytes.
fn push_padded(message: &mut Vec<u8>, text: &[u8]) {
    message.extend_from_slice(text);
    message.resize(message.len().next_multiple_of(4), 0);
}

/// Insists while the server does not answer, because it tells each change only once.
fn read_with_patience(
    attempts: &[(Duration, Duration)],
    mut read: impl FnMut(Duration) -> io::Result<Vec<u8>>,
) -> io::Result<Vec<u8>> {
    let mut last = Err(io::Error::from(io::ErrorKind::TimedOut));
    for &(pause, limit) in attempts {
        thread::sleep(pause);
        last = read(limit);
        if last.is_ok() {
            break;
        }
    }
    last
}

/// Asks the server for its complete layout.
fn read_layout(display: &OsStr, limit: Duration) -> io::Result<Vec<u8>> {
    let seconds = limit.max(Duration::from_millis(100)).as_secs_f64();
    let mut process = Command::new(LIMITER[0])
        .args(&LIMITER[1..])
        .arg(format!("{seconds:.3}"))
        .args([READER, "-w", "0", "-xkb"])
        .arg(display)
        .arg("-")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut text = Vec::new();
    let read = process.stdout.take().map_or(Ok(0), |output| {
        output.take(LAYOUT_LIMIT as u64 + 1).read_to_end(&mut text)
    });
    let status = process.wait()?;
    read?;
    if !status.success() || text.is_empty() || text.len() > LAYOUT_LIMIT {
        return Err(io::Error::other("x11.layout"));
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Write one entry of the cookie file.
    fn entry(display: &str, name: &[u8], data: &[u8]) -> Vec<u8> {
        let mut bytes = vec![1, 0];
        for field in [b"debian", display.as_bytes(), name, data] {
            bytes.extend_from_slice(&u16::try_from(field.len()).unwrap().to_be_bytes());
            bytes.extend_from_slice(field);
        }
        bytes
    }

    // Write one message with a number in its third word.
    fn message(kind: u8, value: u32) -> Vec<u8> {
        let mut bytes = vec![0; MESSAGE];
        bytes[0] = kind;
        bytes[8..12].copy_from_slice(&value.to_le_bytes());
        bytes
    }

    // Only a display of this machine has a number.
    #[test]
    fn only_local_displays_are_accepted() {
        for (name, number) in [
            (":0", Some("0")),
            ("unix:12.0", Some("12")),
            ("host:0", None),
            (":", None),
            (":../0", None),
            ("", None),
        ] {
            assert_eq!(
                display_number(OsStr::new(name)).as_deref(),
                number,
                "{name}"
            );
        }
    }

    // Other displays, other methods and a cut file give no cookie.
    #[test]
    fn cookies_belong_to_the_display() {
        let mut content = entry("1", COOKIE_NAME, b"other");
        content.extend(entry("0", b"XDM", b"method"));
        content.extend(entry("0", COOKIE_NAME, b"mine"));
        content.extend(entry("", COOKIE_NAME, b"any"));
        content.extend_from_slice(&[1, 0, 0]);
        let expected: [&[u8]; 3] = [b"mine", b"any", b""];
        assert_eq!(cookies(&content, b"0"), expected);
        assert_eq!(cookies(&[], b"0"), [b""]);
    }

    // The mapping and the layout property count; a cut message waits for its end.
    #[test]
    fn only_layout_messages_count_as_a_change() {
        let mut partial = message(PROPERTY_NOTIFY, 7);
        partial.extend(message(12, 9));
        let is_other = |partial: &mut Vec<u8>| take_changes(partial, 9, None).0;
        assert!(!is_other(&mut partial));
        partial.extend(message(PROPERTY_NOTIFY, 9));
        partial.truncate(20);
        assert!(!is_other(&mut partial));
        assert_eq!(partial.len(), 20);
        partial.extend_from_slice(&message(PROPERTY_NOTIFY, 9)[20..]);
        assert!(is_other(&mut partial));
        assert!(is_other(&mut message(MAPPING_NOTIFY, 0)));
    }

    // A small server receives the cookie and the subscription to its root window.
    #[test]
    fn the_client_subscribes_to_the_root_window() {
        let (mut client, mut server) = UnixStream::pair().unwrap();
        let answers = thread::spawn(move || {
            let mut setup = [0; 12 + 20 + 4];
            server.read_exact(&mut setup).unwrap();
            assert_eq!(&setup[32..], b"mine");
            let mut body = vec![0; 32 + 4 + 8 + 4];
            (body[16], body[21]) = (3, 1);
            body[44..48].copy_from_slice(&0x55_u32.to_le_bytes());
            let words = u8::try_from(body.len() / 4).unwrap();
            server.write_all(&[1, 0, 11, 0, 0, 0, words, 0]).unwrap();
            server.write_all(&body).unwrap();
            server.write_all(&message(MAPPING_NOTIFY, 0)).unwrap();
            server.write_all(&message(1, 321)).unwrap();
            let mut requests = [0; 24 + 16];
            server.read_exact(&mut requests).unwrap();
            // this server has no keyboard extension
            let mut question = [0; 20];
            server.read_exact(&mut question).unwrap();
            assert_eq!(&question[8..17], b"XKEYBOARD");
            server.write_all(&message(1, 0)).unwrap();
            (word(&requests, 28), word(&requests, 36))
        });
        let watched = subscribe(&mut client, b"mine").unwrap();
        assert_eq!((watched.property, watched.groups), (321, None));
        assert_eq!(answers.join().unwrap(), (Some(0x55), Some(1 << 22)));
    }

    // A server that gives its answer a byte at a time, or accepts nobody, does not hold the reader.
    #[test]
    fn a_slow_server_ends_at_the_limit() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("X0");
        let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        let slow = thread::spawn(move || {
            let (mut server, _) = listener.accept().unwrap();
            while server.write_all(&[1]).is_ok() {
                thread::sleep(Duration::from_millis(20));
            }
        });
        let start = Instant::now();
        let limit = start + Duration::from_millis(200);
        let mut stream = open_stream(&path, limit).unwrap();
        assert!(subscribe(&mut stream, b"").is_err());
        assert!(start.elapsed() < Duration::from_secs(2));
        drop(stream);
        slow.join().unwrap();
        assert!(open_stream(&path, Instant::now()).is_err());
    }

    // One change is told once, so a server that was busy is asked again.
    #[test]
    fn a_layout_that_did_not_come_is_asked_again() {
        let attempts = [(Duration::ZERO, Duration::from_secs(2)); 3];
        let mut count = 0;
        let layout = read_with_patience(&attempts, |_| {
            count += 1;
            match count {
                1 => Err(io::ErrorKind::TimedOut.into()),
                _ => Ok(b"other".to_vec()),
            }
        });
        assert_eq!((layout.unwrap().as_slice(), count), (&b"other"[..], 2));
        assert!(read_with_patience(&attempts, |_| Err(io::ErrorKind::TimedOut.into())).is_err());
    }

    // A server that refuses the cookie gives an error instead of a wait.
    #[test]
    fn a_refusal_is_an_error() {
        let (mut client, mut server) = UnixStream::pair().unwrap();
        server.write_all(&[0, 2, 11, 0, 0, 0, 1, 0]).unwrap();
        server.write_all(b"no\0\0").unwrap();
        let error = subscribe(&mut client, b"").unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
    }
}
