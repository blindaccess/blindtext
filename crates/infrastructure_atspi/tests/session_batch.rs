//! `SesionBus::llamar_lote` against a private `dbus-daemon`: all requests go out without waiting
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
mod linux {
    use std::io::{BufRead, BufReader};
    use std::process::{Child, Command, Stdio};
    use std::time::Duration;

    use infrastructure_atspi::batch::ArgumentsBatch;
    use infrastructure_atspi::session::{ErrorSession, RequestBatch, SessionBus};
    use infrastructure_dbus::{Amount, EndRequest, decode_response_name_has_owner};

    const TIMEOUT: Duration = Duration::from_secs(5);
    const BUS: &str = "org.freedesktop.DBus";
    const FILE_PATH: &[u8] = b"/org/freedesktop/DBus";

    /// a private session bus that is killed when dropped.
    struct BusPrivate {
        child: Child,
        direction_value: String,
    }

    impl BusPrivate {
        fn new_item() -> Self {
            let mut child = Command::new("dbus-daemon")
                .args(["--session", "--nofork", "--print-address=1"])
                .stdout(Stdio::piped())
                .spawn()
                .expect("hace falta dbus-daemon");
            let output_result = child.stdout.take().expect("salida del daemon");
            let mut direction_value = String::new();
            BufReader::new(output_result)
                .read_line(&mut direction_value)
                .expect("dirección del daemon");
            Self {
                child,
                direction_value: direction_value.trim().to_owned(),
            }
        }
    }

    impl Drop for BusPrivate {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    fn bus_id(index_request: usize) -> RequestBatch<'static> {
        let _ = index_request;
        RequestBatch {
            destination: Some(BUS),
            file_path: FILE_PATH,
            interface: BUS,
            member: "GetId",
            call_arguments: ArgumentsBatch::NothingSelected,
        }
    }

    #[test]
    fn forty_requests_run_in_windows_and_each_gets_one_reply() {
        let bus = BusPrivate::new_item();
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
                    ids.push(id.spoken_text().unwrap().to_owned());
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
        let id_loose = session
            .invoke(
                BUS,
                FILE_PATH,
                BUS,
                "GetId",
                b"",
                |_| Ok(()),
                |correspondence| {
                    let Some(Ok(Amount::StringValue(id))) = correspondence.input_values().next()
                    else {
                        return Err(ErrorSession::TypeUnexpected("GetId"));
                    };
                    Ok(id.spoken_text()?.to_owned())
                },
            )
            .unwrap();
        assert_eq!(id_loose, ids[0]);
        session.shut().unwrap();
    }

    #[test]
    fn remote_error_is_batch_reply_and_arguments_are_forwarded() {
        let bus = BusPrivate::new_item();
        let mut session = SessionBus::open_resource(&bus.direction_value, TIMEOUT, |_| {}).unwrap();
        let requests = [
            RequestBatch {
                destination: Some(BUS),
                file_path: FILE_PATH,
                interface: BUS,
                member: "NoExisteEsteMetodo",
                call_arguments: ArgumentsBatch::NothingSelected,
            },
            RequestBatch {
                destination: Some(BUS),
                file_path: FILE_PATH,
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
        let bus = BusPrivate::new_item();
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
