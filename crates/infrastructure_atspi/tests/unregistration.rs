//! `DeregisterEvent` on exit: a courtesy with short deadlines that never changes the result.
//!
//! requires `dbus-daemon`. the two failures that matter on exit are tested with it: the registry does
//! not exist, and the registry exists but does not answer. a scripted bus answers, to see each call.

#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[cfg(not(target_os = "linux"))]
#[test]
#[ignore = "requiere linux y dbus-daemon"]
fn unregistration_requires_linux() {}

#[cfg(target_os = "linux")]
#[path = "common/private_bus.rs"]
mod bus;

#[cfg(target_os = "linux")]
#[path = "common/fake_peer.rs"]
mod fake_peer;

#[cfg(target_os = "linux")]
#[path = "../../infrastructure_dbus/tests/common/address.rs"]
mod address;

#[cfg(target_os = "linux")]
mod linux {
    use std::time::{Duration, Instant};

    use accessible_mirror::LimitsMirror;
    use infrastructure_atspi::access_path::{SummaryDeregistration, unregister_events};
    use infrastructure_atspi::event_list::{RECORD_DESTINATION, session_events};
    use infrastructure_atspi::service::{AtspiServiceConfig, ServiceMirror};
    use infrastructure_atspi::session::SessionBus;
    use infrastructure_dbus::{RequestBus, decode_response_request_name};

    use super::bus::BusPrivate;
    use super::fake_peer::{accept, answer, read_call};

    const TIMEOUT_OPEN: Duration = Duration::from_secs(5);
    const TIMEOUT_SHORT: Duration = Duration::from_secs(1);
    /// only one deadline fits here, and a second one does not.
    const LIMIT_TOTAL: Duration = Duration::from_millis(1950);

    fn session(bus: &BusPrivate) -> SessionBus {
        SessionBus::open_resource(&bus.direction_value, TIMEOUT_OPEN, |_| {}).unwrap()
    }

    fn service(bus: &BusPrivate) -> ServiceMirror {
        let limits = LimitsMirror {
            applications: 4,
            objects_per_application: 64,
            bytes_arena: 64 * 1024,
        };
        ServiceMirror::new(
            session(bus),
            bus.direction_value.clone(),
            limits,
            AtspiServiceConfig::with_environment(Some("1")),
        )
        .unwrap()
    }

    /// a connection that owns the registry name and answers nothing.
    fn record_mute(bus: &BusPrivate) -> SessionBus {
        let mut mute_state = session(bus);
        mute_state
            .call_bus(
                RequestBus::RequestName(RECORD_DESTINATION, 0),
                |correspondence| Ok(decode_response_request_name(correspondence)?),
            )
            .unwrap();
        mute_state
    }

    fn all_omitted() -> SummaryDeregistration {
        SummaryDeregistration {
            unregistered: 0,
            skipped_items: session_events().len(),
        }
    }

    // Each event is given up with its own call, and the next one waits for the answer.
    #[test]
    fn every_event_is_unregistered_by_its_name() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("bus.sock");
        let server = std::os::unix::net::UnixListener::bind(&path).unwrap();
        let registry = std::thread::spawn(move || {
            let mut stream = accept(&server);
            let mut asked = Vec::new();
            while let Some(call) = read_call(&mut stream) {
                match call.member.as_str() {
                    "Hello" => answer(&mut stream, call.serial, Some("s"), |body| {
                        body.write_string(":1.5").unwrap();
                    }),
                    _ => answer(&mut stream, call.serial, Some(""), |_| {}),
                }
                if call.destination == "org.a11y.atspi.Registry" {
                    asked.push([
                        call.path,
                        call.interface,
                        call.member,
                        call.signature,
                        call.text,
                    ]);
                }
            }
            asked
        });
        let address = super::address::unix_path_address(&path);
        let mut session = SessionBus::open_resource(&address, TIMEOUT_OPEN, |_| {}).unwrap();
        let summary = unregister_events(&mut session, TIMEOUT_SHORT);
        session.shut().unwrap();
        let expected = session_events().iter().map(|event| {
            let registry = "/org/a11y/atspi/registry";
            let interface = "org.a11y.atspi.Registry";
            [registry, interface, "DeregisterEvent", "ss", event].map(str::to_owned)
        });
        assert_eq!(registry.join().unwrap(), expected.collect::<Vec<_>>());
        assert_eq!(
            (summary.unregistered, summary.skipped_items),
            (session_events().len(), 0)
        );
    }

    #[test]
    fn no_bus_registration_means_nothing_to_unregister_and_no_error() {
        let bus = BusPrivate::new();
        let mut session = session(&bus);
        let startup_state = Instant::now();
        let summary = unregister_events(&mut session, TIMEOUT_SHORT);
        assert_eq!(summary, all_omitted());
        assert!(
            startup_state.elapsed() < LIMIT_TOTAL,
            "{:?}",
            startup_state.elapsed()
        );
        session.shut().unwrap();
    }

    #[test]
    fn unresponsive_registry_entry_costs_one_timeout() {
        let bus = BusPrivate::new();
        let mute_state = record_mute(&bus);
        let mut session = session(&bus);
        let startup_state = Instant::now();
        let summary = unregister_events(&mut session, TIMEOUT_SHORT);
        let cost = startup_state.elapsed();
        assert_eq!(summary, all_omitted());
        // one deadline and not one for each of the twenty-two events
        assert!(cost >= TIMEOUT_SHORT, "{cost:?}");
        assert!(cost < LIMIT_TOTAL, "{cost:?}");
        session.shut().unwrap();
        mute_state.shut().unwrap();
    }

    #[test]
    fn unregister_close_returns_summary_and_closes_even_on_error() {
        let bus = BusPrivate::new();
        let mute_state = record_mute(&bus);
        let service = service(&bus);
        let startup_state = Instant::now();
        let summary = service.close_unregistering(TIMEOUT_SHORT).unwrap();
        assert_eq!(summary, all_omitted());
        assert!(
            startup_state.elapsed() < LIMIT_TOTAL,
            "{:?}",
            startup_state.elapsed()
        );
        mute_state.shut().unwrap();
    }
}
