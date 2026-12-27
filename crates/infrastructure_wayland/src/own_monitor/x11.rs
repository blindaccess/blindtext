//! A small X11 client that only watches for changes of the keyboard layout.

use std::env;
use std::ffi::{OsStr, OsString};
use std::io::{self, Read, Write};
use std::os::fd::{AsFd, BorrowedFd};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::refresh::Refresh;
use super::seat::{LAYOUT_LIMIT, READS_PER_TURN};

/// Part of every X11 installation of Debian; it writes the whole layout as text.
const READER: &str = "/usr/bin/xkbcomp";
/// Ends the reader if the server does not answer. This process starts its children with the
/// other termination signals blocked, so only `KILL` works.
const LIMITER: [&str; 3] = ["/usr/bin/timeout", "-s", "KILL"];
/// Time for the server to give its layout again after a change.
const REREAD_SECONDS: u64 = 2;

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
    partial: Vec<u8>,
    layout: Option<Vec<u8>>,
    refresh: Refresh,
}

impl X11Display {
    /// Connects to the server named by `DISPLAY` and reads its layout.
    pub(super) fn open(limit: Instant) -> io::Result<Self> {
        let name = env::var_os("DISPLAY").ok_or(io::ErrorKind::NotFound)?;
        let number = display_number(&name).ok_or(io::ErrorKind::InvalidInput)?;
        let remaining = limit
            .saturating_duration_since(Instant::now())
            .max(Duration::from_millis(1));
        let (stream, property) = connect(&number, remaining)?;
        // The layout is read after the subscription, so no change falls between both.
        let layout = read_layout(&name, remaining.as_secs().max(1))?;
        Ok(Self {
            name,
            stream,
            property,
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
            .start(move || read_layout(&name, REREAD_SECONDS));
    }

    /// The connection to watch.
    pub(super) fn descriptor(&self) -> BorrowedFd<'_> {
        self.stream.as_fd()
    }

    /// The newest layout, if it changed since the last call.
    pub(super) fn take_layout(&mut self) -> Option<Vec<u8>> {
        self.layout.take()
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
                    changed |= take_changes(&mut self.partial, self.property);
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

/// Takes the complete messages and says whether one of them announces another layout.
fn take_changes(partial: &mut Vec<u8>, property: u32) -> bool {
    let complete = partial.len() - partial.len() % MESSAGE;
    partial
        .drain(..complete)
        .as_slice()
        .as_chunks::<MESSAGE>()
        .0
        .iter()
        .any(|message| match message[0] & 0x7F {
            MAPPING_NOTIFY => true,
            PROPERTY_NOTIFY => word(message, 8) == Some(property),
            _ => false,
        })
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
fn connect(number: &str, limit: Duration) -> io::Result<(UnixStream, u32)> {
    let mut last = io::Error::from(io::ErrorKind::PermissionDenied);
    for cookie in cookies(&read_cookie_file(), number.as_bytes()) {
        let mut stream = UnixStream::connect(format!("/tmp/.X11-unix/X{number}"))?;
        stream.set_read_timeout(Some(limit))?;
        stream.set_write_timeout(Some(limit))?;
        match subscribe(&mut stream, &cookie) {
            Ok(property) => {
                stream.set_nonblocking(true)?;
                return Ok((stream, property));
            }
            Err(error) => last = error,
        }
    }
    Err(last)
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

/// Opens the session, asks for the property's number and for its changes.
fn subscribe(stream: &mut UnixStream, cookie: &[u8]) -> io::Result<u32> {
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
    read_atom(stream)
}

/// Waits for the reply with the property's number and skips earlier events.
fn read_atom(stream: &mut UnixStream) -> io::Result<u32> {
    let mut message = [0; MESSAGE];
    for _ in 0..64 {
        stream.read_exact(&mut message)?;
        match (message[0], word(&message, 8)) {
            (1, Some(atom)) if atom != 0 => return Ok(atom),
            (0 | 1, _) => break,
            _ => {}
        }
    }
    Err(io::Error::other("x11.property"))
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

/// Asks the server for its complete layout.
fn read_layout(display: &OsStr, seconds: u64) -> io::Result<Vec<u8>> {
    let mut process = Command::new(LIMITER[0])
        .args(&LIMITER[1..])
        .arg(seconds.to_string())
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
    use std::thread;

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
        assert!(!take_changes(&mut partial, 9));
        partial.extend(message(PROPERTY_NOTIFY, 9));
        partial.truncate(20);
        assert!(!take_changes(&mut partial, 9));
        assert_eq!(partial.len(), 20);
        partial.extend_from_slice(&message(PROPERTY_NOTIFY, 9)[20..]);
        assert!(take_changes(&mut partial, 9));
        assert!(take_changes(&mut message(MAPPING_NOTIFY, 0), 9));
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
            (word(&requests, 28), word(&requests, 36))
        });
        assert_eq!(subscribe(&mut client, b"mine").unwrap(), 321);
        assert_eq!(answers.join().unwrap(), (Some(0x55), Some(1 << 22)));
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
