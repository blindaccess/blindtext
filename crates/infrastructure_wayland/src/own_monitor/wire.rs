//! Encodes and decodes the Wayland messages that the seat needs.

use std::collections::VecDeque;
use std::io;

const HEADER: usize = 8;
const DISPLAY: u32 = 1;
pub(super) const REGISTRY: u32 = 2;
const SEAT_INTERFACE: &[u8] = b"wl_seat";
/// The version whose seats can also be given back. The repetition delay comes from the one before.
pub(super) const SEAT_VERSION: u32 = 5;
/// The version from which a keyboard can be given back.
pub(super) const RELEASE_VERSION: u32 = 3;
/// Seats that went away and are remembered. What they said before is read in order, so nothing of the
/// ones from long ago is still on its way.
const OLD_SEATS: usize = 16;

/// The numbers of the objects in use, which tell what each event is about.
#[derive(Debug, Default)]
pub(super) struct Objects {
    pub(super) seat: Option<u32>,
    pub(super) keyboard: Option<u32>,
    /// The seats that went away. Whatever else came from them is old.
    old_seats: VecDeque<u32>,
}

impl Objects {
    /// Leaves the seat in use, whose events are old from now on.
    pub(super) fn retire_seat(&mut self) {
        let Some(seat) = self.seat.take() else {
            return;
        };
        if self.old_seats.len() == OLD_SEATS {
            self.old_seats.pop_front();
        }
        self.old_seats.push_back(seat);
    }

    /// Forgets an object that the compositor has deleted. It says nothing else.
    pub(super) fn forget(&mut self, id: u32) {
        self.old_seats.retain(|seat| *seat != id);
    }
}

/// What the compositor said, already without its framing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Event {
    SeatOffered {
        name: u32,
        version: u32,
    },
    /// An object of the compositor went away.
    Removed {
        name: u32,
    },
    Capabilities(u32),
    /// An object of this client that was given back is gone.
    Deleted {
        id: u32,
    },
    Layout {
        format: u32,
        size: u32,
    },
    /// The layout of a keyboard that is no longer in use, which still brings a descriptor.
    OldLayout,
    Repeat {
        delay: i32,
    },
    Failed,
    Other,
}

/// What this client asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Request {
    GetRegistry {
        id: u32,
    },
    BindSeat {
        registry: u32,
        name: u32,
        version: u32,
        id: u32,
    },
    GetKeyboard {
        seat: u32,
        id: u32,
    },
    ReleaseKeyboard {
        id: u32,
    },
    ReleaseSeat {
        id: u32,
    },
}

impl Request {
    /// Writes the message with its header.
    pub(super) fn encode(self) -> Vec<u8> {
        match self {
            Self::GetRegistry { id } => message(DISPLAY, 1, &id.to_ne_bytes()),
            Self::GetKeyboard { seat, id } => message(seat, 1, &id.to_ne_bytes()),
            Self::ReleaseKeyboard { id } => message(id, 0, &[]),
            Self::ReleaseSeat { id } => message(id, 3, &[]),
            Self::BindSeat {
                registry,
                name,
                version,
                id,
            } => {
                // The interface name carries its length, its final zero and padding to four bytes.
                let mut body = name.to_ne_bytes().to_vec();
                body.extend(8_u32.to_ne_bytes());
                body.extend(SEAT_INTERFACE);
                body.push(0);
                body.extend(version.to_ne_bytes());
                body.extend(id.to_ne_bytes());
                message(registry, 0, &body)
            }
        }
    }
}

/// Joins the object, the opcode and the length with a body.
fn message(object: u32, opcode: u32, body: &[u8]) -> Vec<u8> {
    let length = u32::try_from(HEADER + body.len()).unwrap_or(u32::MAX);
    let mut bytes = object.to_ne_bytes().to_vec();
    bytes.extend((length << 16 | opcode).to_ne_bytes());
    bytes.extend(body);
    bytes
}

/// Reads the first complete event and its length, or nothing if it is still arriving.
pub(super) fn next_event(bytes: &[u8], objects: &Objects) -> io::Result<Option<(Event, usize)>> {
    let (Some(object), Some(frame)) = (word(bytes, 0), word(bytes, 4)) else {
        return Ok(None);
    };
    let length = (frame >> 16) as usize;
    if length < HEADER || !length.is_multiple_of(4) {
        return Err(io::Error::other("wayland.invalid_length"));
    }
    let Some(body) = bytes.get(HEADER..length) else {
        return Ok(None);
    };
    let event = decode(object, frame & 0xFFFF, body, objects)
        .ok_or_else(|| io::Error::other("wayland.invalid_event"))?;
    Ok(Some((event, length)))
}

/// Interprets one body; `None` means that it is cut short.
fn decode(object: u32, opcode: u32, body: &[u8], objects: &Objects) -> Option<Event> {
    match (object, opcode) {
        (DISPLAY, 0) => Some(Event::Failed),
        (DISPLAY, 1) => word(body, 0).map(|id| Event::Deleted { id }),
        (DISPLAY, _) => Some(Event::Other),
        (REGISTRY, _) => decode_registry(opcode, body),
        (id, _) if objects.old_seats.contains(&id) => Some(Event::Other),
        (id, _) if Some(id) == objects.seat => match opcode {
            0 => word(body, 0).map(Event::Capabilities),
            _ => Some(Event::Other),
        },
        (id, _) => decode_keyboard(opcode, body, Some(id) == objects.keyboard),
    }
}

/// Interprets what the compositor offers or takes away.
fn decode_registry(opcode: u32, body: &[u8]) -> Option<Event> {
    match opcode {
        0 => offered(body),
        1 => word(body, 0).map(|name| Event::Removed { name }),
        _ => Some(Event::Other),
    }
}

/// Interprets what a keyboard says; an old one still sends layouts with their descriptor.
fn decode_keyboard(opcode: u32, body: &[u8], current: bool) -> Option<Event> {
    match opcode {
        0 if !current => Some(Event::OldLayout),
        0 => word(body, 0)
            .zip(word(body, 4))
            .map(|(format, size)| Event::Layout { format, size }),
        5 if current => word(body, 4).map(|delay| Event::Repeat {
            delay: delay.cast_signed(),
        }),
        _ => Some(Event::Other),
    }
}

/// Recognizes a seat among the offered objects.
fn offered(body: &[u8]) -> Option<Event> {
    let name = word(body, 0)?;
    let length = usize::try_from(word(body, 4)?).ok()?;
    let interface = body.get(8..8_usize.checked_add(length)?)?;
    let version = word(body, 8 + length.next_multiple_of(4))?;
    Some(if interface.strip_suffix(b"\0") == Some(SEAT_INTERFACE) {
        Event::SeatOffered { name, version }
    } else {
        Event::Other
    })
}

/// One word in the byte order of this computer.
fn word(bytes: &[u8], start: usize) -> Option<u32> {
    let bytes = bytes.get(start..start.checked_add(4)?)?;
    Some(u32::from_ne_bytes(bytes.try_into().ok()?))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::*;

    fn global(name: u32, interface: &[u8], version: u32) -> Vec<u8> {
        let mut body = name.to_ne_bytes().to_vec();
        let length = interface.len() + 1;
        body.extend(u32::try_from(length).unwrap().to_ne_bytes());
        body.extend(interface);
        body.resize(8 + length.next_multiple_of(4), 0);
        body.extend(version.to_ne_bytes());
        message(REGISTRY, 0, &body)
    }

    #[test]
    fn requests_have_the_documented_layout() {
        let words = |request: Request| -> Vec<u32> {
            let bytes = request.encode();
            (0..bytes.len() / 4)
                .map(|index| word(&bytes, index * 4).unwrap())
                .collect()
        };
        assert_eq!(words(Request::GetRegistry { id: 2 }), [1, 12 << 16 | 1, 2]);
        assert_eq!(
            words(Request::GetKeyboard { seat: 3, id: 4 }),
            [3, 12 << 16 | 1, 4]
        );
        assert_eq!(words(Request::ReleaseKeyboard { id: 4 }), [4, 8 << 16]);
        assert_eq!(words(Request::ReleaseSeat { id: 3 }), [3, 8 << 16 | 3]);
        let bind = words(Request::BindSeat {
            registry: 2,
            name: 9,
            version: 4,
            id: 3,
        });
        assert_eq!(bind[..4], [2, 32 << 16, 9, 8]);
        assert_eq!(bind[6..], [4, 3]);
    }

    #[test]
    fn only_a_seat_is_recognized_among_the_offers() {
        let seat = global(7, b"wl_seat", 9);
        assert_eq!(
            next_event(&seat, &Objects::default()).unwrap(),
            Some((
                Event::SeatOffered {
                    name: 7,
                    version: 9
                },
                seat.len()
            ))
        );
        let other = global(8, b"wl_shm", 1);
        assert_eq!(
            next_event(&other, &Objects::default()).unwrap(),
            Some((Event::Other, other.len()))
        );
    }

    #[test]
    fn a_partial_event_waits_and_a_broken_one_fails() {
        let seat = global(7, b"wl_seat", 9);
        for length in 0..seat.len() {
            assert_eq!(
                next_event(&seat[..length], &Objects::default()).unwrap(),
                None
            );
        }
        assert!(next_event(&message(DISPLAY, 0, &[])[..], &Objects::default()).is_ok());
        let mut short = seat.clone();
        short[4..8].copy_from_slice(&(4_u32 << 16).to_ne_bytes());
        assert!(next_event(&short, &Objects::default()).is_err());
        // A length that does not fit in the body is rejected, without reading outside it.
        let mut long = seat;
        long[12..16].copy_from_slice(&u32::MAX.to_ne_bytes());
        assert!(next_event(&long, &Objects::default()).is_err());
    }

    // The numbers of a connection with this keyboard.
    fn with_keyboard(keyboard: u32) -> Objects {
        Objects {
            seat: Some(3),
            keyboard: Some(keyboard),
            old_seats: VecDeque::new(),
        }
    }

    // A seat that went away says nothing more, and it is not taken for a keyboard.
    #[test]
    fn an_old_seat_is_not_heard() {
        let capabilities = |id| message(id, 0, &2_u32.to_ne_bytes());
        let objects = Objects {
            seat: Some(6),
            keyboard: Some(7),
            old_seats: VecDeque::from([3]),
        };
        for (id, expected) in [(3, Event::Other), (6, Event::Capabilities(2))] {
            let (event, _) = next_event(&capabilities(id), &objects).unwrap().unwrap();
            assert_eq!(event, expected);
        }
        let removed = message(REGISTRY, 1, &9_u32.to_ne_bytes());
        let (event, _) = next_event(&removed, &objects).unwrap().unwrap();
        assert_eq!(event, Event::Removed { name: 9 });
    }

    #[test]
    fn only_the_current_keyboard_gives_its_layout_and_repetition() {
        let mut body = 1_u32.to_ne_bytes().to_vec();
        body.extend(600_u32.to_ne_bytes());
        let layout = Event::Layout {
            format: 1,
            size: 600,
        };
        for (id, expected) in [(4, Event::OldLayout), (5, layout)] {
            let bytes = message(id, 0, &body);
            assert_eq!(
                next_event(&bytes, &with_keyboard(5)).unwrap(),
                Some((expected, 16))
            );
        }
        let repeat = message(5, 5, &body);
        assert_eq!(
            next_event(&repeat, &with_keyboard(5)).unwrap(),
            Some((Event::Repeat { delay: 600 }, 16))
        );
        assert_eq!(
            next_event(&repeat, &with_keyboard(6)).unwrap(),
            Some((Event::Other, 16))
        );
    }

    // However many seats come and go, only a few are remembered, and none once it is deleted.
    #[test]
    fn the_old_seats_have_a_limit() {
        let mut objects = Objects::default();
        for id in 3..1_000 {
            objects.seat = Some(id);
            objects.retire_seat();
            assert!(objects.old_seats.len() <= OLD_SEATS);
        }
        assert_eq!(objects.old_seats.back(), Some(&999));
        let deleted = message(DISPLAY, 1, &999_u32.to_ne_bytes());
        let (event, _) = next_event(&deleted, &objects).unwrap().unwrap();
        assert_eq!(event, Event::Deleted { id: 999 });
        objects.forget(999);
        assert!(!objects.old_seats.contains(&999));
    }
}
