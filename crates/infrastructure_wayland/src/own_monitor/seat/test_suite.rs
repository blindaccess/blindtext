//! A compositor of the test gives and takes its seats.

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

// A compositor that never stops sending other messages does not hold the start of the reader.
#[test]
fn a_busy_compositor_without_a_layout_expires() {
    // wl_registry.global of an interface that is not a seat
    let mut offer = Vec::new();
    for word in [REGISTRY, 0, 7, 4] {
        offer.extend_from_slice(&word.to_ne_bytes());
    }
    offer.extend_from_slice(b"out\0");
    offer.extend_from_slice(&1_u32.to_ne_bytes());
    let size = u32::try_from(offer.len()).unwrap() << 16;
    offer[4..8].copy_from_slice(&size.to_ne_bytes());
    let temporary = tempfile::tempdir().unwrap();
    let path = temporary.path().join("socket");
    let compositor = UnixListener::bind(&path).unwrap();
    let start = Instant::now();
    let limit = start + Duration::from_millis(300);
    let mut seat = Seat::new(SocketUnix::establish_connection(&path, limit).unwrap());
    let (mut server, _) = compositor.accept().unwrap();
    // it ends when the seat goes away
    let flood = std::thread::spawn(move || {
        let block = offer.repeat(64);
        while server.write_all(&block).is_ok() {}
    });
    seat.complete_connection(limit).unwrap();
    let error = seat.wait_for_layout(limit).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    assert!(Instant::now() >= limit && start.elapsed() < Duration::from_secs(5));
    drop(seat);
    flood.join().unwrap();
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
