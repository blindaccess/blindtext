//! f04.024: the accessibility bus dies and the service reconnects by itself, with the new address.
//!
//! requires `dbus-daemon`. there is no at-spi registry on the private bus: the `RegisterEvent`s
//! fail, and the reconnection counts them as `registrations_failed` without undoing anything. the
//! discovery of real applications was seen on real GNOME (`docs/plan/estado.md`).

#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[cfg(target_os = "linux")]
#[path = "common/mirror_messages.rs"]
mod armed;
#[cfg(target_os = "linux")]
#[path = "common/private_bus.rs"]
mod bus;

#[cfg(target_os = "linux")]
#[path = "../../infrastructure_dbus/tests/common/address.rs"]
mod address;

#[cfg(not(target_os = "linux"))]
#[test]
#[ignore = "requiere linux y dbus-daemon"]
fn reconnection_requires_linux() {}

#[cfg(target_os = "linux")]
mod linux {
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use accessible_mirror::LimitsMirror;
    use application_layer::queries::NoticeBus;
    use infrastructure_atspi::access_path::BusEnvironment;
    use infrastructure_atspi::batch_events::BatchEvents;
    use infrastructure_atspi::service::AtspiServiceConfig;
    use infrastructure_atspi::service_reconnectable::{
        BusState, OptionsReconnectable, PolicyReconnection, ServiceReconnectable,
    };
    use infrastructure_atspi::session::SessionBus;
    use infrastructure_dbus::MessageText;

    use super::armed::{self, EventTest, ValueEvent};
    use super::bus::BusPrivate;

    type Direction = Arc<Mutex<String>>;
    type LiveReader = ServiceReconnectable<Box<dyn FnMut() -> BusEnvironment>>;

    const APP: &str = ":1.9999";

    fn open_resource(direction_value: &Direction) -> LiveReader {
        open_with_patience(direction_value, None, Duration::from_millis(500))
    }

    /// How long an attempt waits for a bus that says nothing, in the test that frees it itself.
    const PATIENCE_OF_A_MUTE_BUS: Duration = Duration::from_secs(60);

    fn open_with_session(direction_value: &Direction, session: Option<&'static str>) -> LiveReader {
        open_with_patience(direction_value, session, Duration::from_millis(500))
    }

    // Each attempt to connect again has this time.
    fn open_with_patience(
        direction_value: &Direction,
        session: Option<&'static str>,
        patience: Duration,
    ) -> LiveReader {
        let shared = Arc::clone(direction_value);
        let provider: Box<dyn FnMut() -> BusEnvironment> = Box::new(move || BusEnvironment {
            accessibility: Some(shared.lock().unwrap().clone()),
            session: session.map(str::to_owned),
        });
        let mut configuration = AtspiServiceConfig::with_environment(Some("1"));
        configuration.timeout_request = Duration::from_millis(500);
        ServiceReconnectable::open_resource(
            provider,
            OptionsReconnectable {
                slots_channel: 64,
                timeout_connection: Duration::from_secs(5),
                limits: LimitsMirror {
                    applications: 4,
                    objects_per_application: 64,
                    bytes_arena: 64 * 1024,
                },
                configuration,
                policy: PolicyReconnection {
                    wait_initial: Duration::from_millis(50),
                    wait_maximum: Duration::from_millis(200),
                    timeout_connection: patience,
                },
                require_record: false,
            },
        )
        .unwrap()
    }

    /// `children-changed` `add` from the desktop: this is how the service learns that the
    /// application exists.
    fn addition_of_desktop() -> Vec<u8> {
        let mut e = EventTest::accessible_object(
            "/org/a11y/atspi/accessible/root",
            "Object",
            "ChildrenChanged",
            "add",
        )
        .with(
            0,
            ValueEvent::Reference(APP, "/org/a11y/atspi/accessible/root"),
        );
        e.bus = ":1.1";
        armed::event_bytes(&e)
    }

    /// serves until there is a notice or the deadline expires; gathers the events that arrive.
    fn until_notice(live: &mut LiveReader, events: &mut usize) -> Option<NoticeBus> {
        let upper_bound = Instant::now() + Duration::from_secs(10);
        let mut verification_batch = BatchEvents::new();
        while Instant::now() < upper_bound {
            *events += live.populate(&mut verification_batch);
            if let Some(notice) = live.manage(Instant::now()) {
                return Some(notice);
            }
            live.wait_until_ready(Instant::now() + Duration::from_millis(50));
        }
        None
    }

    /// a connection that arrives and leaves makes the bus emit `NameOwnerChanged`, an event that
    /// the service listens to.
    fn cause_event(bus: &BusPrivate) {
        let session =
            SessionBus::open_resource(&bus.direction_value, Duration::from_secs(5), |_| {})
                .unwrap();
        session.shut().unwrap();
    }

    fn until_event(live: &mut LiveReader) -> bool {
        let upper_bound = Instant::now() + Duration::from_secs(5);
        let mut verification_batch = BatchEvents::new();
        while Instant::now() < upper_bound {
            if live.populate(&mut verification_batch) > 0 {
                return true;
            }
            live.manage(Instant::now());
            live.wait_until_ready(Instant::now() + Duration::from_millis(50));
        }
        false
    }

    fn check_record_deferred(live: &mut LiveReader) {
        // The reconnection notice arrives before the recovery ends.
        assert_eq!(
            live.service_ref().summary_statistics().registrations_failed,
            0
        );
        let upper_bound = Instant::now() + Duration::from_secs(2);
        while live.service_ref().summary_statistics().registrations_failed == 0
            && Instant::now() < upper_bound
        {
            let currently = Instant::now();
            live.manage(currently);
            live.wait_until_ready(currently + Duration::from_millis(10));
        }
        // There is no AT-SPI registry on this private bus.
        assert_eq!(
            live.service_ref().summary_statistics().registrations_failed,
            1
        );
    }

    fn has_application(service: &LiveReader) -> bool {
        service
            .service_ref()
            .mirror()
            .application_layer(APP)
            .is_some()
    }

    // The address of the session is of one that has ended, and the accessibility bus works.
    #[test]
    fn a_dead_session_does_not_hold_the_accessibility_bus() {
        let mut first_bus = BusPrivate::new();
        let address: Direction = Arc::new(Mutex::new(first_bus.direction_value.clone()));
        let gone = Some("unix:path=/nonexistent/blindtext-session");
        let mut live = open_with_session(&address, gone);
        assert!(live.session_failure.is_some() && live.initial_activation.is_none());
        cause_event(&first_bus);
        assert!(until_event(&mut live));
        first_bus.terminate_process();
        let mut events = 0;
        assert_eq!(until_notice(&mut live, &mut events), Some(NoticeBus::Lost));
        let second_bus = BusPrivate::new();
        *address.lock().unwrap() = second_bus.direction_value.clone();
        assert_eq!(
            until_notice(&mut live, &mut events),
            Some(NoticeBus::Reconnected)
        );
        cause_event(&second_bus);
        assert!(until_event(&mut live));
    }

    // The bus is there again but says nothing, and meanwhile the user goes on using the keys.
    #[test]
    fn a_bus_that_does_not_answer_holds_nobody() {
        let mut first_bus = BusPrivate::new();
        let address: Direction = Arc::new(Mutex::new(first_bus.direction_value.clone()));
        let mut live = open_with_patience(&address, None, PATIENCE_OF_A_MUTE_BUS);
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("mute.sock");
        let mute = std::os::unix::net::UnixListener::bind(&path).unwrap();
        *address.lock().unwrap() = super::address::unix_path_address(&path);
        // the bus takes the beginning of the authentication and keeps the connection open until the end
        let (began, beginning) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let (mut stream, _) = mute.accept().unwrap();
            let mut first = [0_u8; 6];
            std::io::Read::read_exact(&mut stream, &mut first).unwrap();
            let _ = began.send((first, stream));
        });
        first_bus.terminate_process();
        assert_eq!(until_notice(&mut live, &mut 0), Some(NoticeBus::Lost));
        let limit = Instant::now() + PATIENCE_OF_A_MUTE_BUS / 2;
        let failures =
            |live: &LiveReader| live.service_ref().summary_statistics().reconnections_failed;
        let turn_of = |live: &mut LiveReader| {
            let turn = Instant::now();
            assert!(turn < limit, "the reader does not go on");
            assert_eq!(live.manage(turn), None);
            live.wait_until_ready(turn + Duration::from_millis(20));
        };
        let (mut held, mut turns) = (None, 0);
        while turns < 5 {
            turn_of(&mut live);
            held = held.or_else(|| beginning.try_recv().ok());
            turns += u32::from(held.is_some());
        }
        // the reader went on while the bus had its question and did not answer it
        assert_eq!(held.as_ref().expect("nobody connected").0, *b"\0AUTH ");
        assert_eq!(failures(&live), 0);
        drop(held);
        while failures(&live) == 0 {
            turn_of(&mut live);
        }
    }

    fn assert_attempts_wait_longer(live: &mut LiveReader, lost: Instant) {
        // each attempt waits twice as much as the one before, up to 200 ms
        for (attempt, least) in (1..).zip([50, 150, 350, 550, 750]) {
            while live.service_ref().summary_statistics().reconnections_failed < attempt {
                assert!(
                    lost.elapsed() < Duration::from_secs(20),
                    "it does not try again"
                );
                assert_eq!(live.manage(Instant::now()), None);
                live.wait_until_ready(Instant::now() + Duration::from_millis(20));
            }
            assert!(lost.elapsed() >= Duration::from_millis(least), "{attempt}");
        }
    }

    #[test]
    fn service_reconnects_to_new_address_and_clears_mirror() {
        let mut first_element = BusPrivate::new();
        let direction_value: Direction =
            Arc::new(Mutex::new(first_element.direction_value.clone()));
        let mut live = open_resource(&direction_value);
        assert_eq!(live.current_status(), BusState::Connected);

        // a known application and an event that arrives over the old bus
        let addition = addition_of_desktop();
        live.service()
            .execute_processing(&MessageText::decode_message(&addition).unwrap());
        assert!(has_application(&live));
        cause_event(&first_element);
        assert!(until_event(&mut live), "el evento llega por el bus viejo");

        // the bus dies: it is announced only once and attempts against the old address fail
        first_element.terminate_process();
        let mut events = 0;
        let lost = Instant::now();
        assert_eq!(until_notice(&mut live, &mut events), Some(NoticeBus::Lost));
        assert_eq!(live.current_status(), BusState::Lost);
        assert_attempts_wait_longer(&mut live, lost);

        // the bus returns with another address
        let second_item = BusPrivate::new();
        assert_ne!(second_item.direction_value, first_element.direction_value);
        *direction_value.lock().unwrap() = second_item.direction_value.clone();
        assert_eq!(
            until_notice(&mut live, &mut events),
            Some(NoticeBus::Reconnected)
        );
        assert_eq!(live.current_status(), BusState::Connected);

        let e = live.service_ref().summary_statistics();
        assert_eq!(e.lost_buses, 1);
        assert_eq!(e.reconnected_buses, 1);
        check_record_deferred(&mut live);
        // the unique names were from the previous bus
        assert!(!has_application(&live));

        // events keep arriving over the new connection
        cause_event(&second_item);
        assert!(until_event(&mut live), "el evento llega por el bus nuevo");
        let summary = live
            .close_unregistering(Duration::from_millis(200))
            .unwrap();
        assert!(summary.skipped_items > 0);
    }
}
