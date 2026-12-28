//! A question that does not fit among those in flight is told apart from one that is refused, and
//! it can be asked again once there is room.
//!
//! Requires `dbus-daemon`. On other systems it is ignored.

#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used)]

#[cfg(not(target_os = "linux"))]
#[test]
#[ignore = "requires Linux and dbus-daemon"]
fn questions_without_room_require_linux() {}

#[cfg(target_os = "linux")]
#[path = "common/private_bus.rs"]
mod bus;

#[cfg(target_os = "linux")]
mod linux {
    use std::time::Duration;

    use infrastructure_atspi::access_path::AccessibleObject;
    use infrastructure_atspi::input_event::ReferenceObject;
    use infrastructure_atspi::mirror::LimitsMirror;
    use infrastructure_atspi::service::{
        AtspiServiceConfig, RequestNameRelated, RequestSelectedChild, ServiceMirror,
    };
    use infrastructure_atspi::session::{REQUESTS_SESSION, SessionBus};

    use super::bus::BusPrivate;

    const TIMEOUT: Duration = Duration::from_secs(5);
    const TABS: &str = "/tabs";

    // Open a reader that knows one application, which has a short time to give its cache.
    fn reader_of(bus: &BusPrivate, session: SessionBus, application: &str) -> ServiceMirror {
        let mut configuration = AtspiServiceConfig::with_environment(Some("1"));
        configuration.timeout_request = Duration::from_millis(100);
        configuration.timeout_batch = TIMEOUT;
        let direction = bus.direction_value.clone();
        let mut service =
            ServiceMirror::new_item(session, direction, LimitsMirror::default(), configuration)
                .unwrap();
        service.incorporate(&AccessibleObject {
            sender: application.to_owned(),
            file_path: TABS.to_owned(),
        });
        service
    }

    // Fill the connection with questions that a silent application leaves without an answer.
    #[test]
    fn a_question_without_room_can_be_asked_again() {
        let bus = BusPrivate::new_item();
        let open = || SessionBus::open_resource(&bus.direction_value, TIMEOUT, |_| {}).unwrap();
        let silent = open();
        let sender = silent.name_unique();
        let mut service = reader_of(&bus, open(), sender);
        let owner = |sender| ReferenceObject {
            sender,
            file_path: TABS,
        };
        let mut requests = Vec::new();
        let refusal = loop {
            assert!(requests.len() <= REQUESTS_SESSION, "there is always room");
            let mut request = RequestSelectedChild::new_item();
            match service.start_selected_child(&mut request, owner(sender), 0) {
                Ok(()) => requests.push(request),
                Err(error) => break error,
            }
        };
        assert!(!requests.is_empty() && refusal.lacks_room());
        let mut name = RequestNameRelated::new_item();
        let refusal = service.start_name_related(&mut name, sender, "/tab");
        assert!(refusal.unwrap_err().lacks_room());
        // an application that is gone is not a matter of room
        let mut stranger = RequestSelectedChild::new_item();
        let refusal = service.start_selected_child(&mut stranger, owner(":1.9999"), 0);
        assert!(!refusal.unwrap_err().lacks_room());

        // what was cancelled gives its room back, although nothing else is collected
        for request in &mut requests {
            service.cancel_selected_child(request);
        }
        let upper_bound = std::time::Instant::now() + TIMEOUT;
        while service
            .start_name_related(&mut name, sender, "/tab")
            .is_err()
        {
            assert!(std::time::Instant::now() < upper_bound, "there is no room");
            std::thread::sleep(Duration::from_millis(5));
        }
        service.shut().unwrap();
        silent.shut().unwrap();
    }
}
