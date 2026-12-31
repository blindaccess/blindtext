//! decision d27: an application whose `Cache.GetItems` fails or expires is registered in the
//! mirror, marked as without cache, and its events keep passing through `execute_processing`.
//!
//! f04.023: an application that does not respond is skipped during a pause, is tested again later
//! and recovers by itself when it gives signs of life, without delaying the others.
//!
//! requires `dbus-daemon`. on other systems it is ignored.

#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "common/mirror_messages.rs"]
mod armed;
#[cfg(target_os = "linux")]
#[path = "common/private_bus.rs"]
mod bus;

#[cfg(not(target_os = "linux"))]
#[test]
#[ignore = "requiere linux y dbus-daemon"]
fn service_without_cache_requires_linux() {}

#[cfg(target_os = "linux")]
mod linux {
    use application_layer::queries::{Reply, TextQueries};
    use std::time::{Duration, Instant};

    use accessible_mirror::{Effect, LimitsMirror};
    use domain::TextFixed;
    use infrastructure_atspi::access_path::{AccessibleObject, BusEnvironment};
    use infrastructure_atspi::service::{AtspiServiceConfig, RequestText, ServiceMirror};
    use infrastructure_atspi::service_reconnectable::{
        OptionsReconnectable, PolicyReconnection, ServiceReconnectable,
    };
    use infrastructure_atspi::session::SessionBus;
    use infrastructure_dbus::{
        DataFields, DirectoryPath, MessageText, MethodSignature, OrderBytes, StringValue,
        WriterMessage,
    };

    use super::armed::{self, EventTest, ValueEvent};
    use super::bus::BusPrivate;

    const TIMEOUT_OPEN: Duration = Duration::from_secs(5);
    /// short deadline of the service's requests: the request that expires costs this.
    const TIMEOUT_REQUEST: Duration = Duration::from_millis(500);
    const ROOT: &[u8] = b"/org/a11y/atspi/accessible/root";

    fn service(bus: &BusPrivate) -> ServiceMirror {
        let session =
            SessionBus::open_resource(&bus.direction_value, TIMEOUT_OPEN, |_| {}).unwrap();
        let mut configuration = AtspiServiceConfig::with_environment(Some("1"));
        configuration.timeout_request = TIMEOUT_REQUEST;
        let limits = LimitsMirror {
            applications: 4,
            objects_per_application: 64,
            bytes_arena: 64 * 1024,
        };
        ServiceMirror::new(session, bus.direction_value.clone(), limits, configuration).unwrap()
    }

    /// `children-changed` `add` from the desktop: this is how the service learns that the
    /// application exists.
    fn addition_of_desktop(app: &str) -> Vec<u8> {
        let mut e = EventTest::accessible_object(
            "/org/a11y/atspi/accessible/root",
            "Object",
            "ChildrenChanged",
            "add",
        )
        .with(
            0,
            ValueEvent::Reference(app, "/org/a11y/atspi/accessible/root"),
        );
        // The private bus can assign :1.1 to the application itself.
        e.bus = if app == ":1.1" { ":1.2" } else { ":1.1" };
        armed::input_event(&e)
    }

    /// `Socket.Available` as the real registry sends it: the body carries its known name.
    fn socket_available(sender: &str) -> Vec<u8> {
        let mut buffer_data = vec![0_u8; 512];
        let mut data_fields = DataFields::event_signal(
            DirectoryPath::new(ROOT).unwrap(),
            "org.a11y.atspi.Socket",
            "Available",
            MethodSignature::new(b"(so)").unwrap(),
        );
        data_fields.sender = Some(StringValue::of_text(sender));
        let mut correspondence =
            WriterMessage::event_signal(&mut buffer_data, OrderBytes::Small, 1, &data_fields)
                .unwrap();
        let message_body = correspondence.message_body();
        message_body.open_structure().unwrap();
        message_body
            .write_string("org.a11y.atspi.Registry")
            .unwrap();
        message_body
            .write_path(DirectoryPath::new(ROOT).unwrap())
            .unwrap();
        message_body.close_structure();
        correspondence.complete().unwrap().to_vec()
    }

    fn execute_processing(service: &mut ServiceMirror, bytes: &[u8]) -> Effect {
        service.execute_processing(&MessageText::decode_message(bytes).unwrap())
    }

    fn event_of(sender: &str) -> Vec<u8> {
        let mut e = EventTest::accessible_object(
            "/org/a11y/atspi/accessible/3",
            "Object",
            "StateChanged",
            "focused",
        );
        e.bus = sender;
        armed::input_event(&e)
    }

    fn wait_mark_without_cache(
        live: &mut ServiceReconnectable<impl FnMut() -> BusEnvironment>,
        app: &str,
    ) {
        let upper_bound = Instant::now() + TIMEOUT_OPEN;
        while !live
            .service_ref()
            .without_cache()
            .iter()
            .any(|annotated_item| annotated_item == app)
            && Instant::now() < upper_bound
        {
            let currently = Instant::now();
            live.manage(currently);
            live.wait_until_ready(currently + Duration::from_millis(10));
        }
        assert_eq!(live.service_ref().without_cache(), [app.to_owned()]);
    }

    /// The addition allows focusing before collecting the queries and keeps the no-cache mode.
    fn check_without_cache(
        live: &mut ServiceReconnectable<impl FnMut() -> BusEnvironment>,
        app: &str,
        load_counts: u32,
    ) {
        let effect = execute_processing(live.service(), &addition_of_desktop(app));
        assert_eq!(effect, Effect::Ignored);
        assert!(live.service_ref().mirror().application_layer(app).is_some());
        assert_eq!(live.service_ref().without_cache(), [] as [String; 0]);
        assert_eq!(live.service_ref().summary_statistics().load_counts, 0);
        wait_mark_without_cache(live, app);

        let service = live.service();
        assert_eq!(service.summary_statistics().load_counts, load_counts);
        let filtered_items = service.summary_statistics().events_filtered;
        let effect = execute_processing(service, &event_of(app));
        assert_ne!(effect, Effect::ApplicationUnknown);
        assert_eq!(service.summary_statistics().events_filtered, filtered_items);
        execute_processing(service, &event_of(":1.9998"));
        assert_eq!(
            service.summary_statistics().events_filtered,
            filtered_items + 1
        );
    }

    #[test]
    fn get_items_error_keeps_application_registered_without_cache() {
        let bus = BusPrivate::new();
        let mut live = service_reconnectable(&bus);
        check_without_cache(&mut live, ":1.9999", 1);
    }

    #[test]
    fn expired_toolkit_keeps_application_registered_without_cache() {
        let bus = BusPrivate::new();
        let mut live = service_reconnectable(&bus);
        let mute_state =
            SessionBus::open_resource(&bus.direction_value, TIMEOUT_OPEN, |_| {}).unwrap();
        check_without_cache(&mut live, mute_state.name_unique(), 0);
        mute_state.shut().unwrap();
    }

    #[test]
    fn socket_available_schedules_reregistration_without_adding_an_application() {
        let bus = BusPrivate::new();
        let mut service = service(&bus);
        // the registry is announced from its unique name
        let registration = ":1.77";
        let effect = execute_processing(&mut service, &socket_available(registration));
        assert_eq!(effect, Effect::Ignored);
        // it is not an application: it is not registered, nor is `GetItems` requested from it
        assert!(service.mirror().application_layer(registration).is_none());
        assert!(
            service
                .mirror()
                .application_layer("org.a11y.atspi.Registry")
                .is_none()
        );
        assert_eq!(service.without_cache(), [] as [String; 0]);
        let e = service.summary_statistics();
        assert_eq!(e.load_counts, 0);
        assert_eq!(e.additions_desktop, 0);
        assert_eq!(e.record_available, 1);
        // Processing the signal only leaves the pending work.
        assert_eq!(e.repeated_registrations, 0);
        assert_eq!(e.registrations_failed, 0);
        // the service keeps serving: a normal addition is handled
        execute_processing(&mut service, &addition_of_desktop(":1.9999"));
        assert!(service.mirror().application_layer(":1.9999").is_some());
        service.shut().unwrap();
    }

    fn service_reconnectable(
        bus: &BusPrivate,
    ) -> ServiceReconnectable<impl FnMut() -> BusEnvironment> {
        let direction_value = bus.direction_value.clone();
        let mut configuration = AtspiServiceConfig::with_environment(Some("1"));
        configuration.timeout_request = TIMEOUT_REQUEST;
        ServiceReconnectable::open_resource(
            move || BusEnvironment {
                accessibility: Some(direction_value.clone()),
                session: None,
            },
            OptionsReconnectable {
                slots_channel: 16,
                timeout_connection: TIMEOUT_OPEN,
                limits: LimitsMirror {
                    applications: 4,
                    objects_per_application: 64,
                    bytes_arena: 64 * 1024,
                },
                configuration,
                policy: PolicyReconnection::default(),
                require_record: false,
            },
        )
        .unwrap()
    }

    #[test]
    fn cache_ready_clears_marker_and_schedules_one_retry() {
        let bus = BusPrivate::new();
        let mut live = service_reconnectable(&bus);
        let app = ":1.9999";
        check_without_cache(&mut live, app, 1);
        execute_processing(live.service(), &addition_of_desktop(app));
        assert_eq!(live.service_ref().summary_statistics().load_counts, 1);

        for _ in 0..2 {
            let effect = execute_processing(live.service(), &armed::listing(app));
            assert_eq!(effect, Effect::CacheList);
        }
        assert_eq!(live.service_ref().summary_statistics().load_counts, 1);
        assert_eq!(live.service_ref().without_cache(), [] as [String; 0]);
        wait_mark_without_cache(&mut live, app);
        let service = live.service_ref();
        assert_eq!(service.summary_statistics().load_counts, 2);
        assert!(service.mirror().application_layer(app).is_some());
        assert_eq!(service.without_cache(), [app.to_owned()]);
    }

    // Firefox may enter the desktop before it serves its cache. The bus itself never serves one, so
    // it is asked some times and then left.
    #[test]
    fn an_application_that_refuses_its_cache_is_asked_again() {
        const NAME: &str = "org.freedesktop.DBus";
        let bus = BusPrivate::new();
        let mut live = service_reconnectable(&bus);
        live.service().incorporate(&root_application(NAME));
        assert_eq!(live.service_ref().summary_statistics().load_counts, 1);
        let upper_bound = Instant::now() + Duration::from_secs(6);
        while Instant::now() < upper_bound {
            let currently = Instant::now();
            live.manage(currently);
            live.wait_until_ready(currently + Duration::from_millis(10));
        }
        let service = live.service_ref();
        assert_eq!(service.summary_statistics().load_counts, 5);
        assert_eq!(service.without_cache(), [NAME.to_owned()]);
    }

    fn root_application(bus: &str) -> AccessibleObject {
        AccessibleObject {
            sender: bus.to_owned(),
            file_path: String::from_utf8_lossy(ROOT).into_owned(),
        }
    }

    // Several hung applications cost one short wait between all, and they are taken in later.
    #[test]
    fn hung_applications_do_not_hold_the_start() {
        let bus = BusPrivate::new();
        let mut service = service(&bus);
        let hung: Vec<_> = (0..4)
            .map(|_| SessionBus::open_resource(&bus.direction_value, TIMEOUT_OPEN, |_| {}).unwrap())
            .collect();
        let applications: Vec<_> = hung
            .iter()
            .map(|session| AccessibleObject {
                sender: session.name_unique().to_owned(),
                file_path: String::from_utf8_lossy(ROOT).into_owned(),
            })
            .collect();
        let start = Instant::now();
        service.welcome(&applications, TIMEOUT_REQUEST / 5);
        assert!(start.elapsed() < TIMEOUT_REQUEST);
        for application in &applications {
            let bus = application.sender.as_str();
            assert!(service.mirror().application_layer(bus).is_some());
            assert!(service.is_incorporating(bus));
        }
    }

    #[test]
    fn discovery_registration_records_each_failure_only_once() {
        let bus = BusPrivate::new();
        let mut service = service(&bus);
        let app = ":1.9999";
        let accessible_object = root_application(app);
        // same path that `discover` uses for each listed application
        let summary = service.incorporate(&accessible_object);
        assert!(summary.loading.is_err());
        assert!(service.mirror().application_layer(app).is_some());
        assert_eq!(service.without_cache(), [app.to_owned()]);
        service.incorporate(&accessible_object);
        assert_eq!(service.without_cache(), [app.to_owned()]);
        service.shut().unwrap();
    }

    /// path of any object of the application: the mirror does not know it and the batch requests
    /// it.
    const OBJECT: &str = "/org/a11y/atspi/accessible/3";
    const TIMEOUT_BATCH: Duration = Duration::from_millis(300);
    /// the minimum time that a batch waiting for its deadline takes, with margin for the clock.
    const MINIMUM_BATCH: Duration = Duration::from_millis(270);
    const PAUSE: Duration = Duration::from_millis(600);
    /// default floor of the batch's adapted deadline.
    const FLOOR_BATCH: Duration = Duration::from_millis(20);

    fn service_with_pause(bus: &BusPrivate) -> ServiceMirror {
        let session =
            SessionBus::open_resource(&bus.direction_value, TIMEOUT_OPEN, |_| {}).unwrap();
        let mut configuration = AtspiServiceConfig::with_environment(Some("1"));
        configuration.timeout_request = TIMEOUT_REQUEST;
        configuration.timeout_batch = TIMEOUT_BATCH;
        configuration.pause_without_response = PAUSE;
        let limits = LimitsMirror {
            applications: 4,
            objects_per_application: 64,
            bytes_arena: 64 * 1024,
        };
        ServiceMirror::new(session, bus.direction_value.clone(), limits, configuration).unwrap()
    }

    // Waits a bit more than the first pause. The ones after it are longer.
    fn is_omitted_after_a_pause(service: &ServiceMirror, bus: &str) -> bool {
        std::thread::sleep(PAUSE + Duration::from_millis(100));
        service.omitted_item(bus)
    }

    fn time_elapsed<T>(work: impl FnOnce() -> T) -> (T, Duration) {
        let startup_state = Instant::now();
        let outcome = work();
        (outcome, startup_state.elapsed())
    }

    // An event asks nothing, so it has nothing to wait for.
    fn process_without_asking(service: &mut ServiceMirror, event: &[u8]) {
        let asked = |service: &ServiceMirror| {
            let summary = service.summary_statistics();
            (summary.lots, summary.round_trips)
        };
        let before = asked(service);
        execute_processing(service, event);
        assert_eq!(asked(service), before);
    }

    // A thread that wakes late may find the doubled pause over, but never before its time.
    fn assert_doubled_pause(service: &ServiceMirror, bus: &str, expiry: Instant) {
        let omitted = is_omitted_after_a_pause(service, bus);
        // elapsed is zero while the time given is still to come
        assert!(omitted || expiry.elapsed() >= PAUSE * 2);
    }

    // Another application, while the first is omitted: neither its addition, nor its batch, nor its
    // events wait.
    fn assert_another_does_not_wait(service: &mut ServiceMirror, hung: &str) {
        let living_instance = ":1.9999";
        process_without_asking(service, &addition_of_desktop(living_instance));
        let batch_live = service.batch_focus(living_instance, OBJECT).unwrap();
        assert!(!batch_live.deadline_elapsed, "{batch_live:?}");
        process_without_asking(service, &event_of(living_instance));
        assert!(!service.omitted_item(living_instance));
        let omitted_items: Vec<&str> = service
            .applications_omitted()
            .map(|l| l.bus.as_str())
            .collect();
        assert_eq!(omitted_items, [hung]);
    }

    // It answers again, so it is tried without waiting for the pause.
    fn assert_tried_after_an_event(service: &mut ServiceMirror, hung: &str) {
        execute_processing(service, &event_of(hung));
        assert!(!service.omitted_item(hung));
        assert_eq!(service.summary_statistics().restored_items, 1);
        let (batch, wait_period) = time_elapsed(|| service.batch_focus(hung, OBJECT).unwrap());
        assert!(
            batch.deadline_elapsed && batch.round_trips == 1,
            "{batch:?}"
        );
        assert!(wait_period >= MINIMUM_BATCH, "{wait_period:?}");
        assert_eq!(service.summary_statistics().marked_without_response, 2);
    }

    #[test]
    fn hung_application_costs_one_timeout_without_delaying_others() {
        let bus = BusPrivate::new();
        let mut service = service_with_pause(&bus);
        let mute_state =
            SessionBus::open_resource(&bus.direction_value, TIMEOUT_OPEN, |_| {}).unwrap();
        let hung = mute_state.name_unique().to_owned();

        // the addition of a hung one: the first property expires (one deadline) and the other three
        // and `GetItems` are not retried
        let (_, addition) = time_elapsed(|| service.incorporate(&root_application(&hung)));
        assert!(addition >= TIMEOUT_REQUEST, "esperó el plazo: {addition:?}");
        assert!(
            addition < TIMEOUT_REQUEST * 2,
            "un solo plazo y no varios: {addition:?}"
        );
        assert!(service.omitted_item(&hung));
        assert_eq!(service.summary_statistics().marked_without_response, 1);

        // key: the first batch already skips it, asking nothing
        let batch = service.batch_focus(&hung, OBJECT).unwrap();
        assert!(
            batch.deadline_elapsed && batch.round_trips == 0,
            "{batch:?}"
        );

        assert_another_does_not_wait(&mut service, &hung);

        // after the pause it is tested once: it costs the batch deadline and the pause doubles
        assert!(!is_omitted_after_a_pause(&service, &hung));
        // the pause cannot double before the batch has waited its deadline
        let second_expiry = Instant::now() + MINIMUM_BATCH;
        let (batch, wait_period) = time_elapsed(|| service.batch_focus(&hung, OBJECT).unwrap());
        assert!(batch.deadline_elapsed);
        assert!(wait_period >= MINIMUM_BATCH, "{wait_period:?}");
        let batch = service.batch_focus(&hung, OBJECT).unwrap();
        assert!(batch.deadline_elapsed && batch.round_trips == 0);
        let latency = service.latencies().iter().find(|l| l.bus == hung).unwrap();
        assert_eq!(latency.skipped_cases, 2);
        assert_eq!(latency.expired_items, 1);
        assert!(latency.without_response());

        assert_doubled_pause(&service, &hung, second_expiry);
        assert_tried_after_an_event(&mut service, &hung);

        mute_state.shut().unwrap();
        service.shut().unwrap();
    }

    // The line under the cursor is worth the wait, even when a focus would have expired.
    #[test]
    fn text_request_outlives_the_deadline_of_a_focus() {
        let bus = BusPrivate::new();
        let mut service = service_with_pause(&bus);
        let busy = SessionBus::open_resource(&bus.direction_value, TIMEOUT_OPEN, |_| {}).unwrap();
        let name = busy.name_unique().to_owned();
        execute_processing(&mut service, &addition_of_desktop(&name));
        let mut request = RequestText::new();
        let mut text = TextFixed::<64>::new();
        service
            .start_text(
                &mut request,
                &name,
                OBJECT,
                0,
                domain::TextGranularity::Line,
            )
            .unwrap();
        std::thread::sleep(TIMEOUT_BATCH * 2);
        assert_eq!(
            service.advance_text(&mut request, &mut text).unwrap(),
            Reply::Pending
        );
        // The bus answers for an application that leaves.
        busy.shut().unwrap();
        let upper_bound = Instant::now() + TIMEOUT_OPEN;
        while service.advance_text(&mut request, &mut text).unwrap() == Reply::Pending {
            assert!(Instant::now() < upper_bound, "the request never ended");
            std::thread::sleep(Duration::from_millis(5));
        }
        service.shut().unwrap();
    }

    #[test]
    fn application_exit_clears_its_latency() {
        let bus = BusPrivate::new();
        let mut service = service_with_pause(&bus);
        let living_instance = ":1.9999";
        execute_processing(&mut service, &addition_of_desktop(living_instance));
        service.batch_focus(living_instance, OBJECT).unwrap();
        assert_eq!(service.latencies().len(), 1);
        service.withdraw_application(living_instance);
        assert!(service.latencies().is_empty());
        service.shut().unwrap();
    }

    /// deadline that the application's next focus batch would have today.
    fn timeout_of(service: &ServiceMirror, bus: &str) -> Duration {
        service
            .latencies()
            .iter()
            .find(|l| l.bus == bus)
            .unwrap()
            .timeout_next
    }

    #[test]
    fn deadline_decreases_after_fast_batches_but_stays_above_floor() {
        let bus = BusPrivate::new();
        let mut service = service_with_pause(&bus);
        let living_instance = ":1.9999";
        execute_processing(&mut service, &addition_of_desktop(living_instance));
        for _ in 0..5 {
            let batch = service.batch_focus(living_instance, OBJECT).unwrap();
            assert!(
                !batch.deadline_elapsed && batch.round_trips > 0,
                "{batch:?}"
            );
        }
        let deadline = timeout_of(&service, living_instance);
        assert!(deadline < TIMEOUT_BATCH, "el plazo bajó: {deadline:?}");
        assert!(deadline >= FLOOR_BATCH, "no baja del piso: {deadline:?}");
        // when the application leaves, its history is lost
        service.withdraw_application(living_instance);
        assert!(service.latencies().is_empty());
        service.shut().unwrap();
    }

    #[test]
    fn adapted_timeout_never_falls_below_configured_floor() {
        let bus = BusPrivate::new();
        let session =
            SessionBus::open_resource(&bus.direction_value, TIMEOUT_OPEN, |_| {}).unwrap();
        let mut configuration = AtspiServiceConfig::with_environment(Some("1"));
        configuration.timeout_batch = TIMEOUT_BATCH;
        configuration.floor_timeout_batch = Duration::from_millis(200);
        let limits = LimitsMirror {
            applications: 4,
            objects_per_application: 64,
            bytes_arena: 64 * 1024,
        };
        let mut service =
            ServiceMirror::new(session, bus.direction_value.clone(), limits, configuration)
                .unwrap();
        let living_instance = ":1.9999";
        execute_processing(&mut service, &addition_of_desktop(living_instance));
        for _ in 0..5 {
            service.batch_focus(living_instance, OBJECT).unwrap();
        }
        assert_eq!(
            timeout_of(&service, living_instance),
            Duration::from_millis(200)
        );
        service.shut().unwrap();
    }
}
