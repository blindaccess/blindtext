//! `DeregisterEvent` on exit: a courtesy with short deadlines that never changes the result.
//!
//! requires `dbus-daemon`. there is no fake registry that answers (the loop client cannot answer
//! calls), so the two failures that matter on exit are tested: the registry does not exist, and the
//! registry exists but does not answer. the content of the request is tested in
//! `registro_eventos.rs` and the real call was seen with `dbus-monitor` in the VM.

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
mod linux {
    use std::time::{Duration, Instant};

    use infrastructure_atspi::access_path::{SummaryDeregistration, unregister_events};
    use infrastructure_atspi::event_list::{RECORD_DESTINATION, session_events};
    use infrastructure_atspi::generated::constants::METHOD_ORG_A11Y_ATSPI_REGISTRY_DEREGISTER_EVENT;
    use infrastructure_atspi::mirror::LimitsMirror;
    use infrastructure_atspi::service::{AtspiServiceConfig, ServiceMirror};
    use infrastructure_atspi::session::SessionBus;
    use infrastructure_dbus::{RequestBus, decode_response_request_name};

    use super::bus::BusPrivate;

    const TIMEOUT_OPEN: Duration = Duration::from_secs(5);
    const TIMEOUT_SHORT: Duration = Duration::from_millis(300);
    /// with 22 events and one deadline each, not cutting at the first failure would cost more than
    /// this.
    const LIMIT_TOTAL: Duration = Duration::from_millis(2500);

    fn session(bus: &BusPrivate) -> SessionBus {
        SessionBus::open_resource(&bus.direction_value, TIMEOUT_OPEN, |_| {}).unwrap()
    }

    fn service(bus: &BusPrivate) -> ServiceMirror {
        let limits = LimitsMirror {
            applications: 4,
            objects_per_application: 64,
            bytes_arena: 64 * 1024,
        };
        ServiceMirror::new_item(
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

    #[test]
    fn request_is_registry_deregister_event() {
        assert_eq!(
            METHOD_ORG_A11Y_ATSPI_REGISTRY_DEREGISTER_EVENT,
            "DeregisterEvent"
        );
        assert_eq!(RECORD_DESTINATION, "org.a11y.atspi.Registry");
    }

    #[test]
    fn no_bus_registration_means_nothing_to_unregister_and_no_error() {
        let bus = BusPrivate::new_item();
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
        let bus = BusPrivate::new_item();
        let mute_state = record_mute(&bus);
        let mut session = session(&bus);
        let startup_state = Instant::now();
        let summary = unregister_events(&mut session, TIMEOUT_SHORT);
        let cost = startup_state.elapsed();
        assert_eq!(summary, all_omitted());
        // one deadline and not twenty-two: 22 times 300 ms would be 6.6 s
        assert!(cost >= TIMEOUT_SHORT, "{cost:?}");
        assert!(cost < LIMIT_TOTAL, "{cost:?}");
        session.shut().unwrap();
        mute_state.shut().unwrap();
    }

    #[test]
    fn unregister_close_returns_summary_and_closes_even_on_error() {
        let bus = BusPrivate::new_item();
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
