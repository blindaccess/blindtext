//! Checks that the visible session belongs to this user.
//!
//! An exclusive capture keeps working when the user switches to another virtual terminal, so
//! without this check the reader would receive the keys of another person's session, or the
//! password that the same person types in a text console.

use std::cell::Cell;
use std::env;
use std::fs::{self, File};
use std::io;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::time::{Duration, Instant};

const ACTIVE: &str = "/sys/class/tty/tty0/active";
const SEAT: &str = "/run/systemd/seats/seat0";
const SESSIONS: &str = "/run/systemd/sessions";
const LONGEST_NAME: usize = 16;
/// Time that an answer about the same terminal lasts.
const VALIDITY: Duration = Duration::from_secs(1);

type Name = [u8; LONGEST_NAME];

/// The kernel's record of the visible terminal.
#[derive(Debug)]
pub(super) struct Terminal {
    active: File,
    user: u32,
    /// The terminal of the desktop that this process serves.
    home: Cell<Option<u32>>,
    /// The session where this process started. Only it may be a text console.
    origin: Option<String>,
    answered: Cell<Option<(Name, bool, Instant)>>,
}

impl Terminal {
    /// Fails on a system without virtual terminals, where nothing can be checked.
    pub(super) fn open() -> io::Result<Self> {
        Ok(Self {
            active: File::open(ACTIVE)?,
            user: fs::metadata("/proc/self")?.uid(),
            home: Cell::new(own_terminal()),
            origin: env::var("XDG_SESSION_ID").ok(),
            answered: Cell::new(None),
        })
    }

    /// The file that tells each change of terminal.
    pub(super) const fn changes(&self) -> &File {
        &self.active
    }

    /// Whether the visible terminal shows this user's desktop; any doubt means no.
    pub(super) fn is_ours(&self) -> bool {
        let mut name = [0; LONGEST_NAME];
        let Ok(length) = self.active.read_at(&mut name, 0) else {
            return false;
        };
        let now = Instant::now();
        if let Some((previous, ours, checked)) = self.answered.get()
            && previous == name
            && now.saturating_duration_since(checked) < VALIDITY
        {
            return ours;
        }
        let ours = terminal_number(&name[..length]).is_some_and(|number| self.serves_now(number));
        self.answered.set(Some((name, ours, now)));
        ours
    }

    /// Asks whose terminal it is. Only logind can say that the desktop is now in another one.
    fn serves_now(&self, number: u32) -> bool {
        let home = self.home.get();
        let login = session_is_ours(number, self.user, home, self.origin.as_deref());
        if login == Some(true) {
            self.home.set(Some(number));
        }
        login.unwrap_or_else(|| is_home(number, home) && owns(number, self.user))
    }
}

/// Whether a terminal is the one of this desktop, when logind does not answer. If nobody said which
/// one it is, the visible one may be a text console.
fn is_home(number: u32, home: Option<u32>) -> bool {
    home == Some(number)
}

/// The terminal of the session where this process started, if its login said it.
fn own_terminal() -> Option<u32> {
    env::var("XDG_VTNR").ok()?.parse().ok()
}

/// Whether the terminal belongs to the user, as in a session that controls its own screen.
fn owns(number: u32, user: u32) -> bool {
    fs::metadata(format!("/dev/tty{number}")).is_ok_and(|device| device.uid() == user)
}

/// Asks logind, which also knows a desktop whose display server belongs to root.
fn session_is_ours(
    number: u32,
    user: u32,
    home: Option<u32>,
    origin: Option<&str>,
) -> Option<bool> {
    let read = |id: &str| fs::read_to_string(format!("{SESSIONS}/{id}")).ok();
    let seat = fs::read_to_string(SEAT).ok()?;
    let active = field(&seat, "ACTIVE")?;
    let visible = Session::parse(&read(active)?)?;
    let is_visible = visible.user == user && visible.terminal == number;
    let is_served = match desktops_of(&seat, user, read) {
        Some(desktops) => serves(number, home, &desktops),
        // The desktop of this process may be the one that is missing, so it stays in its place.
        None => home == Some(number),
    };
    Some(is_visible && is_served && !leaves_for_console(&visible, home, origin == Some(active)))
}

/// Whether the visible session is a text login that is not the one of this process. No desktop has
/// moved there, and a later login in the same terminal is another session.
fn leaves_for_console(visible: &Session, home: Option<u32>, is_origin: bool) -> bool {
    !(visible.graphical || is_origin && home == Some(visible.terminal))
}

/// The terminals of the desktops of a user, or nothing if one of the sessions cannot be read whole.
fn desktops_of(seat: &str, user: u32, read: impl Fn(&str) -> Option<String>) -> Option<Vec<u32>> {
    let mut desktops = Vec::new();
    let sessions = field(seat, "SESSIONS")?;
    // A list without the visible session is not whole.
    let has_active = |active| sessions.split_whitespace().any(|id| id == active);
    if !field(seat, "ACTIVE").is_none_or(has_active) {
        return None;
    }
    for id in sessions.split_whitespace() {
        add_desktop(&mut desktops, &read(id)?, user)?;
    }
    Some(desktops)
}

/// Notes the terminal of a session if it is a desktop of this user. Fails if that cannot be known.
fn add_desktop(desktops: &mut Vec<u32>, session: &str, user: u32) -> Option<()> {
    let owner: u32 = field(session, "UID")?.parse().ok()?;
    if owner != user {
        return Some(());
    }
    // A type cut in the middle, or a new one, may be the one of a desktop.
    let kind = field(session, "TYPE")?;
    if !is_graphical(kind) && !matches!(kind, "tty" | "unspecified" | "web") {
        return None;
    }
    if is_graphical(kind) {
        desktops.push(field(session, "VTNR")?.parse().ok()?);
    }
    Some(())
}

/// Whether a type of session is the one of a desktop.
fn is_graphical(kind: &str) -> bool {
    matches!(kind, "wayland" | "x11" | "mir")
}

/// Whether this process serves a terminal of its user, who may have several desktops open.
fn serves(number: u32, home: Option<u32>, desktops: &[u32]) -> bool {
    // A text console counts only when no desktop is open, and another desktop has its own reader.
    let is_desktop = desktops.is_empty() || desktops.contains(&number);
    let leaves_home = home.is_some_and(|home| home != number && desktops.contains(&home));
    // With several desktops and the own one unknown or gone, this one may be of another reader.
    let is_known = home == Some(number) || desktops.len() < 2;
    is_desktop && is_known && !leaves_home
}

/// What matters of a session of logind.
#[derive(Debug, PartialEq, Eq)]
struct Session {
    user: u32,
    terminal: u32,
    graphical: bool,
}

impl Session {
    fn parse(text: &str) -> Option<Self> {
        Some(Self {
            user: field(text, "UID")?.parse().ok()?,
            terminal: field(text, "VTNR")?.parse().ok()?,
            graphical: field(text, "TYPE").is_some_and(is_graphical),
        })
    }
}

/// The value of one line of the form `NAME=value`.
fn field<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    text.lines()
        .find_map(|line| line.strip_prefix(name)?.strip_prefix('='))
}

/// Accepts only `tty` and a number, as the kernel writes it.
fn terminal_number(bytes: &[u8]) -> Option<u32> {
    let name = std::str::from_utf8(bytes).ok()?.trim_end_matches('\n');
    let number = name.strip_prefix("tty")?;
    let valid = !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit());
    valid.then(|| number.parse().ok()).flatten()
}

#[cfg(test)]
mod test_suite {
    use super::{
        Session, desktops_of, field, is_home, leaves_for_console, serves, terminal_number,
    };

    // A console never counts beside a desktop, nor another desktop while the first one is open.
    #[test]
    fn serves_only_the_desktop_where_it_started() {
        assert!(serves(3, None, &[]) && serves(2, None, &[2]) && serves(2, Some(2), &[2, 4]));
        assert!(!serves(3, Some(2), &[2]) && !serves(4, Some(2), &[2, 4]));
        // A service that starts again while another desktop is visible does not take it.
        assert!(!serves(4, None, &[2, 4]) && !serves(2, None, &[2, 4]));
        assert!(serves(2, None, &[2]) && serves(4, Some(4), &[2, 4]));
        // The user left the first desktop and opened another one.
        assert!(serves(4, Some(2), &[4]));
        // It opened two, and nobody can tell which one has no reader.
        assert!(!serves(4, Some(2), &[4, 6]) && !serves(6, Some(2), &[4, 6]));
    }

    // The desktop ended and its user has a text login: the reader does not go there. One that was
    // started from a console stays in its own.
    #[test]
    fn a_text_login_is_not_the_next_desktop() {
        let session = |terminal, graphical| Session {
            user: 1000,
            terminal,
            graphical,
        };
        assert!(leaves_for_console(&session(3, false), Some(2), true));
        assert!(!leaves_for_console(&session(2, false), Some(2), true));
        // a login after the desktop has its terminal, and is another session
        assert!(leaves_for_console(&session(2, false), Some(2), false));
        assert!(!leaves_for_console(&session(3, true), Some(2), false));
        assert!(leaves_for_console(&session(3, false), None, true));
        assert!(!leaves_for_console(&session(3, true), None, false));
    }

    // The desktop of this process may be the one whose record cannot be read.
    #[test]
    fn a_seat_that_is_read_in_part_moves_nobody() {
        let session = |terminal| format!("UID=1000\nTYPE=wayland\nVTNR={terminal}\n");
        let read = |id: &str| match id {
            "2" => Some(session(2)),
            "4" => Some(session(4)),
            "5" => Some("UID=1000\nTYPE=unspecified\n".to_owned()),
            "6" => Some("USER=ana\n".to_owned()),
            "7" => Some("UID=1000\nTYPE=wayland\n".to_owned()),
            "8" => Some("UID=1000\nVTNR=2\n".to_owned()),
            "9" => Some("UID=1001\nTYPE=wayland\n".to_owned()),
            "10" => Some("UID=1000\nVTNR=2\nTYPE=\n".to_owned()),
            "11" => Some("UID=1000\nVTNR=2\nTYPE=wayl".to_owned()),
            _ => None,
        };
        let desktops = |seat: &str| desktops_of(seat, 1000, read);
        assert_eq!(desktops("SESSIONS=2 4 5\n"), Some(vec![2, 4]));
        assert_eq!(desktops("SESSIONS=\n"), Some(vec![]));
        assert_eq!(desktops("SESSIONS=9 4\n"), Some(vec![4]));
        for seat in [
            "ACTIVE=4\n",
            "ACTIVE=4\nSESSIONS=\n",
            "ACTIVE=4\nSESSIONS=2\n",
            "SESSIONS=3 4\n",
            "SESSIONS=6 4\n",
            "SESSIONS=7 4\n",
            "SESSIONS=8 4\n",
            "SESSIONS=10 4\n",
            "SESSIONS=11 4\n",
        ] {
            assert_eq!(desktops(seat), None, "{seat}");
        }
    }

    // Without an answer of logind, another terminal of the same user may be a text console.
    #[test]
    fn a_known_desktop_is_not_left_without_an_answer() {
        assert!(is_home(2, Some(2)));
        assert!(!is_home(4, Some(2)) && !is_home(3, None));
    }

    #[test]
    fn only_a_virtual_terminal_is_accepted() {
        assert_eq!(terminal_number(b"tty2\n"), Some(2));
        assert_eq!(terminal_number(b"tty12"), Some(12));
        for name in [&b""[..], b"tty", b"ttyS0\n", b"tty1/../null", b"\xFFtty1"] {
            assert_eq!(terminal_number(name), None);
        }
    }

    // LightDM leaves the terminal to root, and logind still knows whose desktop it is.
    #[test]
    fn a_session_says_its_user_terminal_and_kind() {
        let text = "# This is private data. Do not parse.\nUID=1000\nUSER=ana\nACTIVE=1\n\
                    TYPE=x11\nORIGINAL_TYPE=x11\nCLASS=user\nVTNR=7\n";
        let session = Session {
            user: 1000,
            terminal: 7,
            graphical: true,
        };
        assert_eq!(Session::parse(text), Some(session));
        assert_eq!(field(text, "TYPE"), Some("x11"));
        assert_eq!(field(text, "SESSIONS"), None);
        let console = text.replace("TYPE=x11", "TYPE=tty");
        assert!(Session::parse(&console).is_some_and(|session| !session.graphical));
        assert_eq!(Session::parse("UID=1000\nTYPE=wayland\n"), None);
    }
}
