//! `SessionBus::call_batch` against a private `dbus-daemon`: all requests go out without waiting
//! for the previous reply, in windows if they do not fit, and the deadline leaves no hung requests.
//!
//! requires `dbus-daemon`. on other systems it is ignored.

#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[cfg(not(target_os = "linux"))]
#[test]
#[ignore = "requiere linux y dbus-daemon"]
fn real_batch_requires_linux() {}

#[cfg(target_os = "linux")]
#[path = "common/private_bus.rs"]
mod private_bus;

#[cfg(target_os = "linux")]
#[path = "common/fake_peer.rs"]
mod fake_peer;

#[cfg(target_os = "linux")]
#[path = "../../infrastructure_dbus/tests/common/address.rs"]
mod address;

#[cfg(target_os = "linux")]
mod linux {
    use std::os::unix::net::UnixListener;
    use std::thread;
    use std::time::Duration;

    use super::fake_peer;
    use super::private_bus::BusPrivate;
    use infrastructure_atspi::batch::ArgumentsBatch;
    use infrastructure_atspi::session::{
        Call, ErrorSession, OptionsSession, REQUESTS_SESSION, RequestBatch, SessionBus,
    };
    use infrastructure_dbus::{Amount, EndRequest, decode_response_name_has_owner};

    const TIMEOUT: Duration = Duration::from_secs(5);
    const BUS: &str = "org.freedesktop.DBus";
    const FILE_PATH: &[u8] = b"/org/freedesktop/DBus";

    fn bus_id(index_request: usize) -> RequestBatch<'static> {
        let _ = index_request;
        RequestBatch {
            destination: Some(BUS),
            path: FILE_PATH,
            interface: BUS,
            member: "GetId",
            call_arguments: ArgumentsBatch::NothingSelected,
        }
    }

    fn id_of_the_bus(session: &mut SessionBus) -> String {
        session
            .invoke(
                Call {
                    destination: Some(BUS),
                    path: FILE_PATH,
                    interface: BUS,
                    member: "GetId",
                    signature: b"",
                },
                |_| Ok(()),
                |correspondence| {
                    let Some(Ok(Amount::StringValue(id))) = correspondence.input_values().next()
                    else {
                        return Err(ErrorSession::TypeUnexpected("GetId"));
                    };
                    Ok(id.text()?.to_owned())
                },
            )
            .unwrap()
    }

    #[test]
    fn forty_requests_run_in_windows_and_each_gets_one_reply() {
        let bus = BusPrivate::new();
        let mut session = SessionBus::open_resource(&bus.direction_value, TIMEOUT, |_| {}).unwrap();
        let requests: Vec<_> = (0..40).map(bus_id).collect();
        let mut seen_items = vec![0_u32; requests.len()];
        let mut ids = Vec::new();
        let summary = session
            .call_batch(
                &requests,
                TIMEOUT,
                |item_index, end_point, correspondence| {
                    assert_eq!(end_point, EndRequest::Response);
                    seen_items[item_index] += 1;
                    let correspondence = correspondence.as_ref().unwrap();
                    let Some(Ok(Amount::StringValue(id))) = correspondence.input_values().next()
                    else {
                        panic!("GetId debe devolver un texto");
                    };
                    ids.push(id.text().unwrap().to_owned());
                },
            )
            .unwrap();
        assert_eq!(summary.replies_received, 40);
        assert_eq!(
            (
                summary.expired_items,
                summary.failed_items,
                summary.delivered_items
            ),
            (0, 0, 40)
        );
        assert!(seen_items.iter().all(|times| *times == 1));
        assert!(
            ids.iter().all(|id| id == &ids[0]),
            "el id del bus no cambia"
        );
        // nothing was left in flight: a later loose request answers its own
        assert_eq!(id_of_the_bus(&mut session), ids[0]);
        session.shut().unwrap();
    }

    // An application that answers only when a whole window has arrived, the last call first.
    fn answer_by_windows(server: &UnixListener, total: usize) {
        let mut stream = fake_peer::accept(server);
        let mut answered = 0;
        while answered < total {
            let window = REQUESTS_SESSION.min(total - answered);
            let calls: Vec<_> = (0..window)
                .map(|_| fake_peer::read_call(&mut stream).expect("a whole window"))
                .collect();
            for call in calls.iter().rev() {
                fake_peer::answer(&mut stream, call.serial, Some("s"), |body| {
                    body.write_string(&call.text).unwrap();
                });
            }
            answered += window;
        }
    }

    #[test]
    fn requests_go_out_by_windows_and_each_reply_reaches_its_index() {
        const TOTAL: usize = 40;
        let folder = tempfile::tempdir().unwrap();
        let socket_path = folder.path().join("peer.sock");
        let server = UnixListener::bind(&socket_path).unwrap();
        let application = thread::spawn(move || answer_by_windows(&server, TOTAL));
        let address = super::address::unix_path_address(&socket_path);
        let options = OptionsSession::straight();
        let mut session = SessionBus::open_with(&address, TIMEOUT, options, |_| {}).unwrap();
        let names: Vec<String> = (0..TOTAL).map(|index| format!("item {index}")).collect();
        let requests: Vec<_> = names
            .iter()
            .map(|name| RequestBatch {
                destination: None,
                path: FILE_PATH,
                interface: BUS,
                member: "Echo",
                call_arguments: ArgumentsBatch::AText(name),
            })
            .collect();
        let mut echoed = vec![String::new(); TOTAL];
        let summary = session
            .call_batch(&requests, TIMEOUT, |item_index, _, correspondence| {
                let correspondence = correspondence.as_ref().unwrap();
                if let Some(Ok(Amount::StringValue(text))) = correspondence.input_values().next() {
                    text.text().unwrap().clone_into(&mut echoed[item_index]);
                }
            })
            .unwrap();
        assert_eq!(summary.replies_received, TOTAL);
        assert_eq!(echoed, names);
        session.shut().unwrap();
        application.join().unwrap();
    }

    #[test]
    fn remote_error_is_batch_reply_and_arguments_are_forwarded() {
        let bus = BusPrivate::new();
        let mut session = SessionBus::open_resource(&bus.direction_value, TIMEOUT, |_| {}).unwrap();
        let requests = [
            RequestBatch {
                destination: Some(BUS),
                path: FILE_PATH,
                interface: BUS,
                member: "NoExisteEsteMetodo",
                call_arguments: ArgumentsBatch::NothingSelected,
            },
            RequestBatch {
                destination: Some(BUS),
                path: FILE_PATH,
                interface: BUS,
                member: "NameHasOwner",
                call_arguments: ArgumentsBatch::AText(BUS),
            },
        ];
        let mut results = [None, None];
        let summary = session
            .call_batch(
                &requests,
                TIMEOUT,
                |item_index, end_point, correspondence| {
                    let has = correspondence
                        .as_ref()
                        .ok()
                        .and_then(|m| decode_response_name_has_owner(m).ok());
                    results[item_index] = Some((end_point, has));
                },
            )
            .unwrap();
        assert_eq!(summary.replies_received, 2);
        assert_eq!(results[0].unwrap().0, EndRequest::ErrorRemote);
        assert_eq!(results[1], Some((EndRequest::Response, Some(true))));
        session.shut().unwrap();
    }

    #[test]
    fn expired_deadline_sends_nothing_and_session_stays_usable() {
        let bus = BusPrivate::new();
        let mut session = SessionBus::open_resource(&bus.direction_value, TIMEOUT, |_| {}).unwrap();
        let requests: Vec<_> = (0..5).map(bus_id).collect();
        let summary = session
            .call_batch(&requests, Duration::ZERO, |_, _, _| {
                panic!("no debe responder")
            })
            .unwrap();
        assert_eq!((summary.delivered_items, summary.replies_received), (0, 0));
        assert_eq!(summary.expired_items, 5);
        // an empty batch does not fail either
        let blank = session.call_batch(&[], TIMEOUT, |_, _, _| {}).unwrap();
        assert_eq!(blank.delivered_items, 0);
        let other_time = session
            .call_batch(&requests, TIMEOUT, |_, _, _| {})
            .unwrap();
        assert_eq!(other_time.replies_received, 5);
        session.shut().unwrap();
    }
}
