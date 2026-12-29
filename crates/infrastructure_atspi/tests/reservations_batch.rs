//! the reused focus batch does not reserve memory from the second batch onward (f11.031).
//!
//! uses a private `dbus-daemon` as the application: it answers requests with fast d-bus errors,
//! which is enough for the batch to open rounds and close them. the first batch warms up the
//! buffers; the following ones are measured with the counting allocator and must give zero
//! reservations.
//!
//! requires Linux and `dbus-daemon`. on other systems it is ignored.

#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[cfg(not(target_os = "linux"))]
#[test]
#[ignore = "requiere linux y dbus-daemon"]
fn batch_reservations_require_linux() {}

#[cfg(target_os = "linux")]
#[path = "common/private_bus.rs"]
mod bus;

#[cfg(target_os = "linux")]
mod linux {
    use application_layer::queries::{CardQueries, StateBatchFocus};
    use std::hint::black_box;
    use std::time::Duration;

    use accessible_mirror::LimitsMirror;
    use ffi_linux::{AllocatorCounter, count_reservations};
    use infrastructure_atspi::access_path::AccessibleObject;
    use infrastructure_atspi::service::{AtspiServiceConfig, ServiceMirror};
    use infrastructure_atspi::session::SessionBus;

    use super::bus::BusPrivate;

    #[global_allocator]
    static ALLOCATOR: AllocatorCounter = AllocatorCounter;

    const BUS: &str = "org.freedesktop.DBus";
    const FILE_PATH: &str = "/org/freedesktop/DBus";
    const TIMEOUT_OPEN: Duration = Duration::from_secs(5);
    /// rounds measured after the first.
    const BATCHES_MEASURED: usize = 3;

    fn service(bus: &BusPrivate) -> ServiceMirror {
        let limits = LimitsMirror {
            applications: 4,
            objects_per_application: 64,
            bytes_arena: 64 * 1024,
        };
        ServiceMirror::new(
            SessionBus::open_resource(&bus.direction_value, TIMEOUT_OPEN, |_| {}).unwrap(),
            bus.direction_value.clone(),
            limits,
            AtspiServiceConfig::with_environment(Some("1")),
        )
        .unwrap()
    }

    /// runs a batch until it ends, reusing the storage of the same `batch`. One that asked nothing, or
    /// that ended by its deadline, says nothing of what a batch costs.
    fn run_batch(
        service: &mut ServiceMirror,
        batch: &mut infrastructure_atspi::service::BatchFocus,
    ) {
        loop {
            match service.advance_batch_focus(batch).unwrap() {
                StateBatchFocus::InProgress => {}
                StateBatchFocus::Completed(result) => {
                    assert!(!result.deadline_elapsed && result.round_trips > 0);
                    return;
                }
            }
        }
    }

    #[test]
    fn reused_batch_does_not_allocate_after_first_item() {
        let bus = BusPrivate::new();
        let mut service = service(&bus);
        let application_layer = AccessibleObject {
            sender: BUS.to_owned(),
            file_path: FILE_PATH.to_owned(),
        };
        service.incorporate(black_box(&application_layer));
        assert!(
            service.mirror().application_layer(BUS).is_some(),
            "la aplicación de prueba no quedó registrada"
        );

        let (_, control) = count_reservations(|| black_box(vec![0_u8; 4096]));
        assert!(control > 0, "el contador no detectó la reserva de control");

        // the first batch reserves its own: it leaves the session and batch buffers with room.
        let mut batch = service.start_batch_focus(BUS, FILE_PATH).unwrap();
        run_batch(&mut service, &mut batch);

        for turnaround in 2..=BATCHES_MEASURED {
            let (outcome, reservations) = count_reservations(|| {
                service.restart_batch_focus(&mut batch, BUS, FILE_PATH)?;
                run_batch(&mut service, &mut batch);
                Ok::<(), application_layer::queries::QueryRefusal>(())
            });
            outcome.unwrap();
            assert_eq!(
                reservations, 0,
                "el lote {turnaround} reservó {reservations} veces"
            );
        }
    }
}
