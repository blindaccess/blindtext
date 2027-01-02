//! Regressions of the monitor over the loop, and real framing of a local socket.
//!
//! Does not test authentication, D-Bus opening, permissions nor a compositor.

#![allow(clippy::unwrap_used, clippy::result_large_err)] // failures of the setup have to fail the test.

use super::control::{ControlRecord, OperationControlKeyboard};
use super::guard::{CAPTURE_EXPIRED, GuardCapture};
use super::owner_names::NameUniqueInline;
use super::signals::{StateMonitor, process_signal};
use super::*;
use crate::capture::StateCaptureKeyboard;
use crate::identity::ErrorIdentityCompositor;
use crate::keyboard;
use crate::shortcuts::{MasksLock, Shortcuts};
use crate::state_snapshot::ErrorCapacityShortcuts;
use concurrency::create_ring;
use infrastructure_dbus::{Amount, Flags, StateReception, StringValue, TypeMessage, TypeUnique};
use infrastructure_dbus::{
    ConfigurationLoop, ConnectionUnix, DataFields, DirectoryPath, ErrorResponse, InputConnection,
    LoopDbus, MessageText, MethodSignature, OrderBytes, Reception, WriterMessage,
};
use std::io::{Read, Write};
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::UnixListener;
use std::sync::atomic::Ordering;

use std::time::{Duration, Instant};

const TIMEOUT: Duration = Duration::from_secs(2);

#[test]
fn excess_variants_do_not_change_pending_window_or_capture() {
    let (mut monitor, mut peer) = scenario();
    let startup_state = Instant::now();
    monitor
        .schedule_shortcuts(Shortcuts::exact(&[], &[(0xffc1, 0)]), startup_state)
        .unwrap();
    let upper_bound = monitor.control.pane.upper_bound();
    let capture = monitor.state_control().capture;
    let error = monitor
        .schedule_shortcuts(
            Shortcuts::with_locks(
                &[],
                &[(0xffc1, 0); 123],
                MasksLock {
                    capital_letters: 0x20,
                    numeric: 0x10,
                },
            ),
            startup_state + Duration::from_millis(1),
        )
        .unwrap_err();
    assert!(matches!(
        error,
        ErrorMonitorKeyboard::CapacityShortcuts(ErrorCapacityShortcuts::MessageExceeded {
            bytes_required: 4104,
            bytes_available: 4096,
            keystrokes_emitted: 492,
            bytes_destination: 5,
        })
    ));
    assert_eq!(monitor.control.pane.upper_bound(), upper_bound);
    assert_eq!(monitor.control.pending.keystrokes(), [(0xffc1, 0)]);
    assert_eq!(monitor.state_control().capture, capture);
    require_without_sending(&mut peer);
    monitor
        .handle_shortcuts(startup_state + Duration::from_millis(10), TIMEOUT)
        .unwrap();
    assert_eq!(read_record(&mut peer).1, [(0xffc1, 0)]);
    monitor.shut().unwrap();
}

fn respond_credential_bus(peer: &mut UnixStream, serial: u32, credential: u32) {
    let mut buffer_data = [0_u8; 512];
    let data_fields = DataFields {
        serial_response: Some(serial),
        sender: Some(StringValue::of_text("org.freedesktop.DBus")),
        signature: Some(MethodSignature::new(b"u").unwrap()),
        ..DataFields::default()
    };
    let mut correspondence = WriterMessage::new(
        &mut buffer_data,
        OrderBytes::Small,
        (TypeMessage::ReturnMethod, Flags::default()),
        100,
        &data_fields,
    )
    .unwrap();
    correspondence.message_body().write_u32(credential).unwrap();
    peer.write_all(correspondence.complete().unwrap()).unwrap();
}

#[test]
fn identity_rejects_same_uid_peer_before_watch_or_capture() {
    let (mut monitor, mut peer) = scenario();
    let uid = std::fs::metadata("/proc/self").unwrap().uid();
    let work = std::thread::spawn(move || {
        let asset_owner = *monitor.current_status.asset_owner.get().unwrap();
        let outcome = monitor.verify_identity_owner(&asset_owner, Instant::now() + TIMEOUT);
        assert!(matches!(
            outcome,
            Err(ErrorMonitorKeyboard::IdentityCompositor {
                source_object: ErrorIdentityCompositor::NoAllowed,
                close_out: None,
            })
        ));
    });
    for (method, credential) in [
        ("GetConnectionUnixProcessID", std::process::id()),
        ("GetConnectionUnixUser", uid),
    ] {
        let bytes = read_message(&mut peer);
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        let masthead = correspondence.masthead();
        assert_eq!(
            masthead.data_fields.destination.unwrap().bytes(),
            b"org.freedesktop.DBus"
        );
        assert_eq!(masthead.data_fields.member.unwrap().text().unwrap(), method);
        assert_eq!(masthead.data_fields.signature_body().bytes(), b"s");
        let mut message_body = correspondence.message_body();
        assert_eq!(message_body.read_string().unwrap().text().unwrap(), ":1.42");
        assert_eq!(message_body.remaining(), 0);
        respond_credential_bus(&mut peer, masthead.fixed.serial, credential);
    }
    // EOF, with no later Ping, WatchKeyboard, SetKeyGrabs nor GrabKeyboard.
    require_eof(&mut peer);
    work.join().unwrap();
}

// A real connection and the other end of its socket, in a new folder where nothing is in the way.
fn couple() -> (ConnectionUnix, UnixStream) {
    let folder = tempfile::tempdir().unwrap();
    let socket_path = folder.path().join("update.sock");
    let server = UnixListener::bind(&socket_path).unwrap();
    let direction_value = crate::test_address::unix_path_address(&socket_path);
    let mut connection =
        ConnectionUnix::establish_connection(&direction_value, Instant::now() + TIMEOUT).unwrap();
    let (peer, _) = server.accept().unwrap();
    assert!(connection.confirm_connection().unwrap());
    peer.set_read_timeout(Some(TIMEOUT)).unwrap();
    peer.set_write_timeout(Some(TIMEOUT)).unwrap();
    (connection, peer)
}

fn state_with_owner() -> StateMonitor {
    let state = StateMonitor::default();
    let owner = NameUniqueInline::new(":1.42").unwrap();
    state.asset_owner.set(owner).unwrap();
    state
}

pub(crate) fn scenario() -> (MonitorKeyboard, UnixStream) {
    let (connection, peer) = couple();
    let close_out = Arc::new(UnixStream::from(
        connection.as_fd().try_clone_to_owned().unwrap(),
    ));
    let shutdown_monitor = Arc::downgrade(&close_out);
    let current_status = Arc::new(state_with_owner());
    let state_callback = Arc::clone(&current_status);
    let guard = Arc::new(GuardCapture::new());
    let guard_loop = Arc::clone(&guard);
    let shutdown_guard = Arc::clone(&close_out);
    let (mut send_events, events) = create_ring(16).unwrap();
    let configuration = ConfigurationLoop {
        requests: 1,
        orders: 4,
        bytes_message: 4096,
        bytes_output: 16384,
        bytes_reception: 16384,
    };
    let mut storage = [0_u8; 4096];
    let input_entry = InputConnection::new(Reception::new(&mut storage), false);
    let (threadlet, client) = LoopDbus::launch_with_guard(
        configuration,
        connection,
        &input_entry,
        move |correspondence| {
            process_signal(correspondence, &state_callback, &mut send_events, || {
                close_out.shutdown(Shutdown::Both)
            });
        },
        move || guard_loop.watch(|| shutdown_guard.shutdown(Shutdown::Both)),
    )
    .unwrap();
    let _ = current_status.answers.set((&client).into());
    let monitor = MonitorKeyboard {
        threadlet: Some(threadlet),
        client,
        events,
        current_status,
        unsuccessful: false,
        context: 8,
        close_out: shutdown_monitor,
        guard,
        control: ControlRecord::default(),
    };
    (monitor, peer)
}

fn read_message(peer: &mut UnixStream) -> Vec<u8> {
    let mut storage = [0_u8; 4096];
    let mut reception = Reception::new(&mut storage);
    let upper_bound = Instant::now() + TIMEOUT;
    while reception.first_message().unwrap().is_none() {
        assert!(
            Instant::now() < upper_bound,
            "no llegó el registro completo"
        );
        let StateReception::Incomplete {
            necessary_items,
            available_items,
        } = reception.current_status().unwrap()
        else {
            panic!("se esperaba un marco incompleto");
        };
        // Does not consume bytes of another message, so the test detects extra sends.
        let missing = necessary_items - available_items;
        let read_values = peer.read(&mut reception.space_free()[..missing]).unwrap();
        assert_ne!(read_values, 0, "cierre antes de recibir el registro");
        reception.confirm(read_values).unwrap();
    }
    reception.first_message().unwrap().unwrap().to_vec()
}

fn read_record(peer: &mut UnixStream) -> (u32, Vec<(u32, u32)>) {
    let bytes = read_message(peer);
    let correspondence = MessageText::decode_message(&bytes).unwrap();
    let masthead = correspondence.masthead();
    assert_eq!(masthead.fixed.value_type, TypeMessage::CallMethod);
    assert_eq!(masthead.data_fields.destination.unwrap().bytes(), b":1.42");
    assert_eq!(masthead.data_fields.member.unwrap().bytes(), b"SetKeyGrabs");
    assert_eq!(masthead.data_fields.signature_body().bytes(), b"aua(uu)");
    let mut message_body = correspondence.message_body();
    let Amount::List(mut modifiers) = message_body
        .fetch_value(TypeUnique::new(b"au").unwrap())
        .unwrap()
    else {
        panic!("se esperaba lista de modificadores");
    };
    assert!(modifiers.next().is_none());
    let Amount::List(keystrokes) = message_body
        .fetch_value(TypeUnique::new(b"a(uu)").unwrap())
        .unwrap()
    else {
        panic!("se esperaba lista de pulsaciones");
    };
    let mut pairs = Vec::new();
    for input_entry in keystrokes {
        let Ok(Amount::Structure(mut data_fields)) = input_entry else {
            panic!("se esperaba par de u32");
        };
        let Some(Ok(Amount::U32(symbol))) = data_fields.next() else {
            panic!("faltó keysym");
        };
        let Some(Ok(Amount::U32(mask))) = data_fields.next() else {
            panic!("faltó máscara");
        };
        assert!(data_fields.next().is_none());
        pairs.push((symbol, mask));
    }
    assert_eq!(message_body.remaining(), 0);
    (masthead.fixed.serial, pairs)
}

#[derive(Clone, Copy)]
enum Response {
    Empties,
    Distant,
    WithBody,
}

fn respond(peer: &mut UnixStream, serial: u32, response: Response) {
    respond_from(peer, serial, response, Some(":1.42"));
}

fn respond_from(peer: &mut UnixStream, serial: u32, response: Response, sender: Option<&str>) {
    let mut buffer_data = [0_u8; 512];
    let data_fields = DataFields {
        serial_response: Some(serial),
        sender: sender.map(StringValue::of_text),
        name_error: matches!(response, Response::Distant)
            .then_some(StringValue::of_text("org.blindtext.RejectedError")),
        signature: Some(if matches!(response, Response::WithBody) {
            MethodSignature::new(b"u").unwrap()
        } else {
            MethodSignature::EMPTIES
        }),
        ..DataFields::default()
    };
    let value_type = if matches!(response, Response::Distant) {
        TypeMessage::Error
    } else {
        TypeMessage::ReturnMethod
    };
    let mut correspondence = WriterMessage::new(
        &mut buffer_data,
        OrderBytes::Small,
        (value_type, Flags::default()),
        100,
        &data_fields,
    )
    .unwrap();
    if matches!(response, Response::WithBody) {
        correspondence.message_body().write_u32(123).unwrap();
    }
    peer.write_all(correspondence.complete().unwrap()).unwrap();
}

fn require_without_sending(peer: &mut UnixStream) {
    peer.set_nonblocking(true).unwrap();
    let outcome = peer.read(&mut [0_u8; 1]);
    peer.set_nonblocking(false).unwrap();
    assert!(matches!(outcome, Err(error) if error.kind() == std::io::ErrorKind::WouldBlock));
}

fn confirm_per_getter(monitor: &mut MonitorKeyboard, quantity: u64) {
    let upper_bound = Instant::now() + TIMEOUT;
    while monitor.state_shortcuts().confirmed_items < quantity {
        assert!(
            Instant::now() < upper_bound,
            "el getter no confirmó la actualización"
        );
        assert!(monitor.next_event().unwrap().is_none());
        std::thread::park_timeout(Duration::from_millis(1));
    }
    assert_eq!(monitor.state_shortcuts().confirmed_items, quantity);
}

fn wait_error_per_getter(monitor: &mut MonitorKeyboard) -> ErrorMonitorKeyboard {
    let upper_bound = Instant::now() + TIMEOUT;
    loop {
        assert!(
            Instant::now() < upper_bound,
            "el getter no devolvió el error"
        );
        match monitor.next_event() {
            Ok(event) => assert!(event.is_none()),
            Err(error) => return error,
        }
        std::thread::park_timeout(Duration::from_millis(1));
    }
}

/// The compositor accepts the table that is in flight.
fn accept_table(monitor: &mut MonitorKeyboard, peer: &mut UnixStream, serial: u32, order: u64) {
    respond(peer, serial, Response::Empties);
    confirm_per_getter(monitor, order);
}

/// Takes the whole keyboard, as the first operation of the monitor.
fn capture_everything(monitor: &mut MonitorKeyboard, peer: &mut UnixStream, currently: Instant) {
    monitor.schedule_capture_total(true).unwrap();
    monitor.handle_control(currently, TIMEOUT).unwrap();
    let serial = read_capture(peer, true);
    respond_and_confirm_control(monitor, peer, serial, 1);
}

/// Asks for a single key without modifiers.
fn schedule_key(monitor: &mut MonitorKeyboard, symbol: u32, currently: Instant) {
    monitor
        .schedule_shortcuts(Shortcuts::exact(&[], &[(symbol, 0)]), currently)
        .unwrap();
}

/// Attends control some milliseconds after the start.
fn attend(monitor: &mut MonitorKeyboard, base: Instant, millis: u64) -> StateControlKeyboard {
    monitor
        .handle_control(base + Duration::from_millis(millis), TIMEOUT)
        .unwrap()
}

/// What is known of the total capture: whether it was confirmed, what is wanted and if it goes.
const fn capture_state(confirmed_item: bool, goal: bool, in_flight: bool) -> StateCaptureKeyboard {
    StateCaptureKeyboard {
        confirmed_item,
        goal,
        in_flight,
    }
}

fn require_eof(peer: &mut UnixStream) {
    assert_eq!(peer.read(&mut [0_u8; 1]).unwrap(), 0);
}

#[test]
fn changes_close_together_go_in_one_table() {
    let (mut monitor, mut peer) = scenario();
    let base = Instant::now();
    schedule_key(&mut monitor, 97, base);
    schedule_key(&mut monitor, 98, base + Duration::from_millis(5));
    assert_eq!(attend(&mut monitor, base, 9).shortcuts.sent_items, 0);
    require_without_sending(&mut peer);
    attend(&mut monitor, base, 10);
    assert_eq!(read_record(&mut peer).1, [(98, 0)]);
    monitor.shut().unwrap();
}

#[test]
fn getter_confirms_without_sending_and_keeps_last_table_in_flight() {
    let (mut monitor, mut peer) = scenario();
    let base = Instant::now();
    schedule_key(&mut monitor, 98, base);
    attend(&mut monitor, base, 10);
    let (serial, pairs) = read_record(&mut peer);
    assert_eq!(pairs, [(98, 0)]);

    // Do not reply yet: the next configuration must stay pending and be replaced.
    schedule_key(&mut monitor, 99, base + Duration::from_millis(11));
    schedule_key(&mut monitor, 100, base + Duration::from_millis(19));
    let current_status = attend(&mut monitor, base, 30).shortcuts;
    assert!(current_status.in_flight);
    assert_eq!(current_status.sent_items, 1);
    require_without_sending(&mut peer);
    accept_table(&mut monitor, &mut peer, serial, 1);
    let current_status = monitor.state_shortcuts();
    assert!(!current_status.in_flight);
    assert_eq!(current_status.sent_items, 1);
    let expected_limit = base + Duration::from_millis(21);
    assert_eq!(current_status.limit_pending, Some(expected_limit));
    require_without_sending(&mut peer);

    attend(&mut monitor, base, 30);
    let (serial, pairs) = read_record(&mut peer);
    assert_eq!(pairs, [(100, 0)]);
    accept_table(&mut monitor, &mut peer, serial, 2);
    assert_eq!(monitor.state_shortcuts().sent_items, 2);
    assert_eq!(monitor.state_shortcuts().limit_pending, None);
    monitor.shut().unwrap();
}

#[test]
fn rejected_reply_invalid_reply_and_timeout_close_before_returning_error() {
    for response in [Some(Response::Distant), Some(Response::WithBody), None] {
        let (mut monitor, mut peer) = scenario();
        let base = Instant::now();
        monitor
            .schedule_shortcuts(Shortcuts::exact(&[], &[(97, 0)]), base)
            .unwrap();
        let deadline = if response.is_none() {
            Duration::from_millis(250)
        } else {
            TIMEOUT
        };
        monitor
            .handle_shortcuts(base + Duration::from_millis(10), deadline)
            .unwrap();
        let (serial, pairs) = read_record(&mut peer);
        assert_eq!(pairs, [(97, 0)]);
        if let Some(response) = response {
            respond(&mut peer, serial, response);
        }
        let error = wait_error_per_getter(&mut monitor);
        let ErrorMonitorKeyboard::Update { failure, close_out } = error else {
            panic!("se esperaba un fallo terminal de actualización");
        };
        assert_eq!(close_out, None);
        match response {
            Some(Response::Distant) => {
                let ErrorUpdateShortcuts::Remote(remote) = failure else {
                    panic!("se esperaba el nombre de error remoto");
                };
                assert_eq!(remote.object_name(), "org.blindtext.RejectedError");
            }
            Some(Response::WithBody) => assert!(matches!(
                failure,
                ErrorUpdateShortcuts::Response(ErrorResponse::SignatureUnexpected { .. })
            )),
            None => assert_eq!(failure, ErrorUpdateShortcuts::Deadline),
            Some(Response::Empties) => unreachable!("no forma parte de esta tabla de fallos"),
        }
        assert_eq!(monitor.state_shortcuts().confirmed_items, 0);
        require_eof(&mut peer); // monitor sigue vivo: EOF precede a cerrar/drop.
        let error_repeated = wait_error_per_getter(&mut monitor);
        assert!(matches!(
            error_repeated,
            ErrorMonitorKeyboard::Update { .. }
        ));
        monitor.shut().unwrap();
    }
}

#[test]
fn exhausted_context_is_not_reused_or_sent_and_requests_close() {
    let (mut monitor, mut peer) = scenario();
    monitor.context = u64::MAX;
    let base = Instant::now();
    monitor
        .schedule_shortcuts(Shortcuts::exact(&[], &[(97, 0)]), base)
        .unwrap();
    let error = monitor
        .handle_shortcuts(base + Duration::from_millis(10), TIMEOUT)
        .unwrap_err();
    assert!(matches!(
        error,
        ErrorMonitorKeyboard::Update {
            failure: ErrorUpdateShortcuts::ContextExhausted,
            close_out: None,
        }
    ));
    assert_eq!(monitor.context, u64::MAX);
    assert_eq!(monitor.state_shortcuts().sent_items, 0);
    assert_eq!(monitor.state_shortcuts().confirmed_items, 0);
    require_eof(&mut peer);
    monitor.shut().unwrap();
}

#[test]
fn loop_shutdown_releases_transport_without_getter_or_monitor_drop() {
    let (mut monitor, mut peer) = scenario();
    peer.shutdown(Shutdown::Write).unwrap();
    require_eof(&mut peer);
    let upper_bound = Instant::now() + TIMEOUT;
    while monitor.close_out.upgrade().is_some() {
        assert!(
            Instant::now() < upper_bound,
            "el monitor retuvo el transporte terminado"
        );
        std::thread::park_timeout(Duration::from_millis(1));
    }
    assert_eq!(monitor.state_shortcuts().sent_items, 0);
    assert_eq!(monitor.state_shortcuts().confirmed_items, 0);
    assert!(matches!(
        wait_error_per_getter(&mut monitor),
        ErrorMonitorKeyboard::ClosedState
    ));
    monitor.shut().unwrap();
}

#[test]
fn only_owner_confirms_and_bus_can_only_reject() {
    for (response, sender) in [
        (Response::Empties, Some(":1.43")),
        (Response::Empties, None),
        (Response::Empties, Some("org.freedesktop.DBus")),
        (Response::Distant, Some("org.freedesktop.DBus")),
    ] {
        let (mut monitor, mut peer) = scenario();
        let startup_state = Instant::now();
        monitor
            .schedule_shortcuts(Shortcuts::exact(&[], &[(97, 0)]), startup_state)
            .unwrap();
        monitor
            .handle_shortcuts(startup_state + Duration::from_millis(10), TIMEOUT)
            .unwrap();
        let (serial, _) = read_record(&mut peer);
        respond_from(&mut peer, serial, response, sender);
        let ErrorMonitorKeyboard::Update { failure, close_out } =
            wait_error_per_getter(&mut monitor)
        else {
            panic!("se esperaba fallo de origen o rechazo del bus");
        };
        assert_eq!(close_out, None);
        if matches!(response, Response::Distant) {
            let ErrorUpdateShortcuts::Remote(remote) = failure else {
                panic!("el error del bus debe conservar su nombre");
            };
            assert_eq!(remote.object_name(), "org.blindtext.RejectedError");
        } else {
            assert_eq!(failure, ErrorUpdateShortcuts::SenderUnexpected);
        }
        assert_eq!(monitor.state_shortcuts().confirmed_items, 0);
        require_eof(&mut peer);
        monitor.shut().unwrap();
    }
}

fn read_capture(peer: &mut UnixStream, activate: bool) -> u32 {
    let bytes = read_message(peer);
    let correspondence = MessageText::decode_message(&bytes).unwrap();
    let masthead = correspondence.masthead();
    assert_eq!(masthead.fixed.value_type, TypeMessage::CallMethod);
    assert_eq!(masthead.data_fields.destination.unwrap().bytes(), b":1.42");
    assert_eq!(
        masthead.data_fields.path.unwrap().bytes(),
        b"/org/freedesktop/a11y/Manager"
    );
    assert_eq!(
        masthead.data_fields.interface.unwrap().bytes(),
        b"org.freedesktop.a11y.KeyboardMonitor"
    );
    let method = if activate {
        b"GrabKeyboard".as_slice()
    } else {
        b"UngrabKeyboard".as_slice()
    };
    assert_eq!(masthead.data_fields.member.unwrap().bytes(), method);
    assert_eq!(masthead.data_fields.signature_body().bytes(), b"");
    assert_eq!(correspondence.message_body().remaining(), 0);
    masthead.fixed.serial
}

fn respond_and_confirm_control(
    monitor: &mut MonitorKeyboard,
    peer: &mut UnixStream,
    serial: u32,
    quantity: u64,
) {
    respond(peer, serial, Response::Empties);
    let upper_bound = Instant::now() + TIMEOUT;
    while monitor.state_control().confirmed_items < quantity {
        assert!(
            Instant::now() < upper_bound,
            "el getter no confirmó el control"
        );
        assert!(monitor.next_event().unwrap().is_none());
        std::thread::park_timeout(Duration::from_millis(1));
    }
    assert_eq!(monitor.state_control().confirmed_items, quantity);
    assert_eq!(monitor.state_control().in_flight, None);
    // A confirmation collected by input cannot dispatch the next target.
    require_without_sending(peer);
}

#[test]
fn priority_capture_preserves_shortcuts_and_opposite_target_in_flight() {
    let (mut monitor, mut peer) = scenario();
    let base = Instant::now();
    monitor
        .schedule_shortcuts(Shortcuts::exact(&[], &[(97, 0)]), base)
        .unwrap();
    monitor.schedule_capture_total(true).unwrap();
    let current_status = attend(&mut monitor, base, 20);
    assert_eq!(
        current_status.in_flight,
        Some(OperationControlKeyboard::CaptureTotal(true))
    );
    assert_eq!(current_status.sent_items, 1);
    assert_eq!(current_status.shortcuts.sent_items, 0);
    assert!(!current_status.shortcuts.in_flight);
    let serial = read_capture(&mut peer, true);

    monitor.schedule_capture_total(false).unwrap();
    monitor
        .schedule_shortcuts(
            Shortcuts::exact(&[], &[(98, 0)]),
            base + Duration::from_millis(21),
        )
        .unwrap();
    let current_status = attend(&mut monitor, base, 30);
    assert_eq!(current_status.sent_items, 1);
    assert_eq!(current_status.capture, capture_state(false, false, true));
    require_without_sending(&mut peer);
    respond_and_confirm_control(&mut monitor, &mut peer, serial, 1);
    assert_eq!(
        monitor.state_control().capture,
        capture_state(true, false, false)
    );

    attend(&mut monitor, base, 30);
    let serial = read_capture(&mut peer, false);
    respond_and_confirm_control(&mut monitor, &mut peer, serial, 2);
    assert_eq!(
        monitor.state_control().capture,
        capture_state(false, false, false)
    );
    assert_eq!(monitor.state_shortcuts().sent_items, 0);
    attend(&mut monitor, base, 30);
    assert_waits_for_the_table(&mut monitor, &mut peer, base);
    monitor.shut().unwrap();
}

/// A capture asked for while a table is in flight goes only after its answer.
fn assert_waits_for_the_table(monitor: &mut MonitorKeyboard, peer: &mut UnixStream, base: Instant) {
    let (serial, pairs) = read_record(peer);
    assert_eq!(pairs, [(98, 0)]);
    monitor.schedule_capture_total(true).unwrap();
    let current_status = attend(monitor, base, 40);
    assert_eq!(current_status.sent_items, 3);
    assert_eq!(
        current_status.in_flight,
        Some(OperationControlKeyboard::Shortcuts)
    );
    require_without_sending(peer);
    respond_and_confirm_control(monitor, peer, serial, 3);
    assert_eq!(monitor.state_shortcuts().confirmed_items, 1);
    assert!(monitor.state_control().capture.goal);
    assert!(!monitor.state_control().capture.confirmed_item);

    attend(monitor, base, 40);
    let serial = read_capture(peer, true);
    respond_and_confirm_control(monitor, peer, serial, 4);
    assert!(monitor.state_control().capture.confirmed_item);
    assert_eq!(monitor.state_shortcuts().sent_items, 1);
    assert_eq!(monitor.state_shortcuts().confirmed_items, 1);
}

#[test]
fn releasing_in_flight_preserves_recapture_request() {
    let (mut monitor, mut peer) = scenario();
    let currently = Instant::now();
    monitor.schedule_capture_total(true).unwrap();
    monitor.handle_control(currently, TIMEOUT).unwrap();
    let serial = read_capture(&mut peer, true);
    respond_and_confirm_control(&mut monitor, &mut peer, serial, 1);
    monitor.schedule_capture_total(false).unwrap();
    monitor.handle_control(currently, TIMEOUT).unwrap();
    let serial = read_capture(&mut peer, false);
    // Matches the previous confirmation, but not what is in flight.
    monitor.schedule_capture_total(true).unwrap();
    let current_status = monitor.handle_control(currently, TIMEOUT).unwrap();
    assert_eq!(current_status.sent_items, 2);
    assert_eq!(current_status.capture, capture_state(true, true, true));
    require_without_sending(&mut peer);
    respond_and_confirm_control(&mut monitor, &mut peer, serial, 2);
    assert_eq!(
        monitor.state_control().capture,
        capture_state(false, true, false)
    );
    monitor.handle_control(currently, TIMEOUT).unwrap();
    let serial = read_capture(&mut peer, true);
    respond_and_confirm_control(&mut monitor, &mut peer, serial, 3);
    assert!(monitor.state_control().capture.confirmed_item);
    assert_eq!(monitor.state_shortcuts().sent_items, 0);
    assert_eq!(monitor.state_shortcuts().confirmed_items, 0);
    monitor.shut().unwrap();
}

#[test]
fn over_12_global_operations_do_not_exhaust_contexts_or_add_shortcuts() {
    let (mut monitor, mut peer) = scenario();
    for number in 1..=16_u64 {
        let activate = !number.is_multiple_of(2);
        monitor.schedule_capture_total(activate).unwrap();
        let current_status = monitor.handle_control(Instant::now(), TIMEOUT).unwrap();
        assert_eq!(current_status.sent_items, number);
        assert_eq!(
            current_status.in_flight,
            Some(OperationControlKeyboard::CaptureTotal(activate))
        );
        let serial = read_capture(&mut peer, activate);
        respond_and_confirm_control(&mut monitor, &mut peer, serial, number);
        assert_eq!(monitor.state_control().capture.confirmed_item, activate);
        assert_eq!(monitor.state_shortcuts().sent_items, 0);
        assert_eq!(monitor.state_shortcuts().confirmed_items, 0);
        assert!(!monitor.state_shortcuts().in_flight);
    }
    assert_eq!(monitor.context, 24); // eight of preparation in this fixture, and sixteen controls.
    monitor.shut().unwrap();
}

#[derive(Clone, Copy)]
enum FailureCapture {
    Remote,
    Body,
    Deadline,
    Originator,
}

impl FailureCapture {
    /// Answers as this failure does, or not at all.
    fn answer(self, peer: &mut UnixStream, serial: u32) {
        match self {
            FailureCapture::Remote => respond(peer, serial, Response::Distant),
            FailureCapture::Body => respond(peer, serial, Response::WithBody),
            FailureCapture::Deadline => {}
            FailureCapture::Originator => {
                respond_from(peer, serial, Response::Empties, Some(":1.43"));
            }
        }
    }

    /// Checks that the monitor tells this same failure.
    fn assert_told(self, failure: &ErrorUpdateShortcuts) {
        match self {
            FailureCapture::Remote => {
                let ErrorUpdateShortcuts::Remote(remote) = failure else {
                    panic!("se esperaba conservar el error remoto");
                };
                assert_eq!(remote.object_name(), "org.blindtext.RejectedError");
            }
            FailureCapture::Body => assert!(matches!(
                failure,
                ErrorUpdateShortcuts::Response(ErrorResponse::SignatureUnexpected { .. })
            )),
            FailureCapture::Deadline => assert_eq!(*failure, ErrorUpdateShortcuts::Deadline),
            FailureCapture::Originator => {
                assert_eq!(*failure, ErrorUpdateShortcuts::SenderUnexpected);
            }
        }
    }
}

#[test]
fn capture_or_release_failure_closes_without_confirming_failed_target() {
    // One variant per cause from the shared validator, exercising activate and release.
    for (activate, cause) in [
        (true, FailureCapture::Remote),
        (false, FailureCapture::Body),
        (true, FailureCapture::Deadline),
        (false, FailureCapture::Originator),
    ] {
        let (mut monitor, mut peer) = scenario();
        let currently = Instant::now();
        if !activate {
            capture_everything(&mut monitor, &mut peer, currently);
        }
        let previous = monitor.state_control();
        monitor.schedule_capture_total(activate).unwrap();
        let deadline = if matches!(cause, FailureCapture::Deadline) {
            Duration::from_millis(250)
        } else {
            TIMEOUT
        };
        monitor.handle_control(currently, deadline).unwrap();
        let serial = read_capture(&mut peer, activate);
        cause.answer(&mut peer, serial);
        let ErrorMonitorKeyboard::Update { failure, close_out } =
            wait_error_per_getter(&mut monitor)
        else {
            panic!("se esperaba el fallo terminal del control de captura");
        };
        assert_eq!(close_out, None);
        cause.assert_told(&failure);
        let after = monitor.state_control();
        assert_eq!(after.confirmed_items, previous.confirmed_items);
        assert_eq!(
            after.capture.confirmed_item,
            previous.capture.confirmed_item
        );
        assert_eq!(monitor.state_shortcuts().confirmed_items, 0);
        assert_eq!(monitor.state_shortcuts().sent_items, 0);
        require_eof(&mut peer); // before the monitor closes; no grab can be left without control.
        let ErrorMonitorKeyboard::Update {
            failure: reiterated_value,
            ..
        } = wait_error_per_getter(&mut monitor)
        else {
            panic!("se perdió el diagnóstico terminal");
        };
        assert_eq!(reiterated_value, failure);
        monitor.shut().unwrap();
    }
}

#[test]
fn in_flight_capture_expires_and_closes_without_owner_intervention() {
    let (mut monitor, mut peer) = scenario();
    monitor.schedule_capture_total(true).unwrap();
    monitor.handle_control(Instant::now(), TIMEOUT).unwrap();
    let serial = read_capture(&mut peer, true);
    // The ack is available but the owner stays stopped and does not collect it.
    respond(&mut peer, serial, Response::Empties);
    let end_point =
        u64::try_from(monitor.guard.origin_state.elapsed().as_nanos()).unwrap() + 40_000_000;
    monitor.guard.deadline.store(end_point, Ordering::Release);
    monitor.client.wake_guard().unwrap();
    require_eof(&mut peer);
    assert!(matches!(
        monitor.next_event(),
        Err(ErrorMonitorKeyboard::CaptureExpired { .. })
    ));
    assert!(!monitor.state_control().capture.confirmed_item);
    assert!(matches!(
        monitor.renew_capture_total(),
        Err(ErrorMonitorKeyboard::CaptureExpired { .. })
    ));
}

#[test]
fn timeout_invalidates_collected_confirmation_without_owner_attention() {
    let (mut monitor, mut peer) = scenario();
    monitor.schedule_capture_total(true).unwrap();
    monitor.handle_control(Instant::now(), TIMEOUT).unwrap();
    let serial = read_capture(&mut peer, true);
    respond_and_confirm_control(&mut monitor, &mut peer, serial, 1);
    assert!(monitor.state_control().capture.confirmed_item);

    let end_point =
        u64::try_from(monitor.guard.origin_state.elapsed().as_nanos()).unwrap() + 40_000_000;
    monitor.guard.deadline.store(end_point, Ordering::Release);
    monitor.client.wake_guard().unwrap();
    require_eof(&mut peer);

    // Neither `handle_control` nor `next_event` is called after expiry.
    let current_status = monitor.state_control();
    assert!(current_status.capture.confirmed_item); // the last answer observed, not an invented Ungrab.
    assert!(current_status.capture_expired);
    assert_eq!(current_status.shutdown_capture, None);
}

#[test]
fn close_waits_for_loop_and_returns_timeout_shutdown_errno() {
    let (monitor, _peer) = scenario();
    let close_out = ErrorShutdownMonitor::from(std::io::Error::from_raw_os_error(9));
    assert!(monitor.guard.close_out.set(Some(close_out)).is_ok());
    monitor
        .guard
        .deadline
        .store(CAPTURE_EXPIRED, Ordering::Release);

    let error = monitor.shut().unwrap_err();
    let ErrorMonitorKeyboard::CaptureExpired {
        close_out: Some(cause),
    } = error
    else {
        panic!("cerrar perdió el diagnóstico del vencimiento");
    };
    assert_eq!(cause.errno, Some(9));
}

#[test]
fn renew_then_release_cancels_timeout_without_closing_connection() {
    let (mut monitor, mut peer) = scenario();
    monitor.schedule_capture_total(true).unwrap();
    monitor.handle_control(Instant::now(), TIMEOUT).unwrap();
    let serial = read_capture(&mut peer, true);
    respond_and_confirm_control(&mut monitor, &mut peer, serial, 1);
    // the deadline is near, and the renewal has to move it away
    let near = monitor.guard.origin_state.elapsed() + Duration::from_secs(1);
    let near = u64::try_from(near.as_nanos()).unwrap();
    monitor.guard.deadline.store(near, Ordering::Release);
    monitor.renew_capture_total().unwrap();
    let far = near + u64::try_from(Duration::from_secs(2).as_nanos()).unwrap();
    assert!(monitor.guard.deadline.load(Ordering::Acquire) >= far);
    monitor.schedule_capture_total(false).unwrap();
    monitor.handle_control(Instant::now(), TIMEOUT).unwrap();
    let serial = read_capture(&mut peer, false);
    respond_and_confirm_control(&mut monitor, &mut peer, serial, 2);
    assert_eq!(monitor.guard.deadline.load(Ordering::Acquire), 0);
    assert!(matches!(
        monitor.renew_capture_total(),
        Err(ErrorMonitorKeyboard::Configuration)
    ));
    monitor.shut().unwrap();
}

#[test]
fn timeout_is_terminal_and_records_shutdown_error() {
    // the limit passed a second ago, whatever the clock says between two looks
    let guard = GuardCapture {
        origin_state: Instant::now().checked_sub(Duration::from_secs(1)).unwrap(),
        ..GuardCapture::new()
    };
    guard.deadline.store(1, Ordering::Release);
    let (following, halt) = guard.watch(|| Err(std::io::Error::from_raw_os_error(9)));
    assert_eq!(following, None);
    assert!(halt);
    assert!(matches!(
        guard.renew(true),
        Err(ErrorMonitorKeyboard::CaptureExpired {
            close_out: Some(ErrorShutdownMonitor { errno: Some(9), .. })
        })
    ));
    assert!(!guard.disarm());
    assert_eq!(guard.close_out.get().unwrap().unwrap().errno, Some(9));
    assert!(guard.error_expiry().to_string().contains("Some(9)"));
}

fn processor_for_learning() -> application_layer::reader_keys::ProcessorShortcuts<'static> {
    use application_layer::reader_keys::{
        ProfileKeyboard, TableShortcuts, prepare_modifiers_reader,
    };
    application_layer::reader_keys::ProcessorShortcuts::new(
        TableShortcuts::new(&[]).unwrap(),
        prepare_modifiers_reader(ProfileKeyboard::Desktop, false, &[]).unwrap(),
        domain::OperatingMode::Focus,
    )
}

fn register_failure_reception(current_status: &StateMonitor, close_out: &Weak<UnixStream>) {
    current_status.fail_operation(&ErrorReceptionMonitor::Overflowed, || {
        close_out.upgrade().unwrap().shutdown(Shutdown::Both)
    });
}

#[test]
fn learning_rejects_failed_monitor_despite_healthy_control() {
    use crate::learning::{CauseLearning, LearningKeyboard};
    let (monitor, mut peer) = scenario();
    register_failure_reception(&monitor.current_status, &monitor.close_out);
    let control = monitor.state_control();
    assert!(!control.capture.confirmed_item);
    assert!(!control.capture.goal);
    assert!(!control.capture_expired);
    assert!(control.in_flight.is_none());
    let Err(error) = LearningKeyboard::new(monitor, processor_for_learning()) else {
        panic!("el constructor aceptó un monitor fallado");
    };
    assert!(matches!(
        error.cause,
        CauseLearning::Monitor(ErrorMonitorKeyboard::Reception(
            ErrorReceptionMonitor::Overflowed
        ))
    ));
    require_eof(&mut peer);
}

#[test]
fn learning_rejects_output_and_fails_after_receive_failure() {
    use crate::learning::{CauseLearning, LearningKeyboard, StateLearning};
    let (monitor, mut peer) = scenario();
    let current_status = Arc::clone(&monitor.current_status);
    let close_out = monitor.close_out.clone();
    let mut session = LearningKeyboard::new(monitor, processor_for_learning()).unwrap();
    session.enter().unwrap();
    register_failure_reception(&current_status, &close_out);
    let error = session.request_output().unwrap_err();
    assert!(matches!(
        error.cause,
        CauseLearning::Monitor(ErrorMonitorKeyboard::Reception(
            ErrorReceptionMonitor::Overflowed
        ))
    ));
    assert_eq!(session.current_status(), StateLearning::Failure);
    assert!(matches!(
        session.request_output().unwrap_err().cause,
        CauseLearning::SessionFinished
    ));
    require_eof(&mut peer);
    session.shut().unwrap();
}

// Sends the letter a from the compositor.
fn send_key(peer: &mut UnixStream) {
    let mut buffer_data = [0_u8; 512];
    let mut data_fields = DataFields::event_signal(
        DirectoryPath::new(keyboard::PATH_MONITOR_KEYBOARD.as_bytes()).unwrap(),
        keyboard::INTERFACE_MONITOR_KEYBOARD,
        "KeyEvent",
        MethodSignature::new(b"buuuq").unwrap(),
    );
    data_fields.sender = Some(StringValue::of_text(":1.42"));
    let mut signal =
        WriterMessage::event_signal(&mut buffer_data, OrderBytes::Small, 31, &data_fields).unwrap();
    let body = signal.message_body();
    body.write_boolean(false).unwrap();
    for value in [0, 97, 97] {
        body.write_u32(value).unwrap();
    }
    body.write_u16(38).unwrap();
    peer.write_all(signal.complete().unwrap()).unwrap();
}

// The input thread wakes up once with both, and the key belongs to the table that was in force.
#[test]
fn a_key_knows_whether_its_table_had_been_confirmed() {
    for answers_first in [true, false] {
        let (mut monitor, mut peer) = scenario();
        let base = Instant::now();
        monitor
            .schedule_shortcuts(Shortcuts::exact(&[], &[(97, 0)]), base)
            .unwrap();
        monitor
            .handle_shortcuts(base + Duration::from_millis(10), TIMEOUT)
            .unwrap();
        let (serial, _) = read_record(&mut peer);
        if answers_first {
            respond(&mut peer, serial, Response::Empties);
            send_key(&mut peer);
        } else {
            send_key(&mut peer);
            respond(&mut peer, serial, Response::Empties);
        }
        let limit = Instant::now() + TIMEOUT;
        while monitor
            .handle_shortcuts(Instant::now(), TIMEOUT)
            .unwrap()
            .confirmed_items
            == 0
        {
            assert!(Instant::now() < limit, "the answer did not come");
        }
        let key = loop {
            if let Some(key) = monitor.next_received().unwrap() {
                break key;
            }
            assert!(Instant::now() < limit, "the key did not come");
        };
        assert_eq!(key.after >= monitor.last_confirmation(), answers_first);
        monitor.shut().unwrap();
    }
}
