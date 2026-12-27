//! ownership of the tls interval used by the callback fixtures.
#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used)]

#[path = "../examples/support/callback_measurement.rs"]
mod callback_measurement;

use std::sync::Mutex;
use std::sync::atomic::Ordering;

use callback_measurement::{MeasurementCallback, ResultMeasurement};
use ffi_linux::{AllocatorCounter, start_count_thread};

#[global_allocator]
static ALLOCATOR: AllocatorCounter = AllocatorCounter;

// only serializes these tests outside the intervals; the callback does not use locks.
static TURN: Mutex<()> = Mutex::new(());

fn finish_work(measurement: &mut MeasurementCallback, outcome: &ResultMeasurement) {
    for _ in 0..3 {
        drop(measurement.before_of_process(outcome, false));
    }
}

#[test]
fn owned_interval_measures_one_reservation_and_releases_thread() {
    let _turn = TURN.lock().unwrap();
    let outcome = ResultMeasurement::default();
    let mut measurement = MeasurementCallback::default();
    drop(measurement.before_of_process(&outcome, true));
    finish_work(&mut measurement, &outcome);

    assert!(outcome.measurement_finished.load(Ordering::Acquire));
    assert!(!outcome.error_measurement.load(Ordering::Acquire));
    assert_eq!(outcome.reservations_rust.load(Ordering::Acquire), 1);
    assert!(start_count_thread().is_some());

    let following = ResultMeasurement::default();
    let mut another_item = MeasurementCallback::default();
    drop(another_item.before_of_process(&following, false));
    finish_work(&mut another_item, &following);
    assert!(following.measurement_finished.load(Ordering::Acquire));
    assert!(!following.error_measurement.load(Ordering::Acquire));
    assert_eq!(following.reservations_rust.load(Ordering::Acquire), 0);
}

#[test]
fn rejected_start_does_not_close_or_pollute_foreign_counter() {
    let _turn = TURN.lock().unwrap();
    let outcome = ResultMeasurement::default();
    let mut measurement = MeasurementCallback::default();
    let guard_foreign = start_count_thread().unwrap();
    drop(measurement.before_of_process(&outcome, true));
    finish_work(&mut measurement, &outcome);
    let reservations_foreign = Some(guard_foreign.complete());

    assert!(outcome.measurement_finished.load(Ordering::Acquire));
    assert!(outcome.error_measurement.load(Ordering::Acquire));
    assert_eq!(reservations_foreign, Some(0));
}

#[test]
fn second_helper_does_not_steal_first_interval() {
    let _turn = TURN.lock().unwrap();
    let result_own = ResultMeasurement::default();
    let mut own = MeasurementCallback::default();
    let result_foreign = ResultMeasurement::default();
    let mut unrelated = MeasurementCallback::default();
    drop(own.before_of_process(&result_own, false));
    drop(unrelated.before_of_process(&result_foreign, true));
    finish_work(&mut unrelated, &result_foreign);
    finish_work(&mut own, &result_own);

    assert!(result_foreign.measurement_finished.load(Ordering::Acquire));
    assert!(result_foreign.error_measurement.load(Ordering::Acquire));
    assert!(result_own.measurement_finished.load(Ordering::Acquire));
    assert!(!result_own.error_measurement.load(Ordering::Acquire));
    assert_eq!(result_own.reservations_rust.load(Ordering::Acquire), 0);
}

#[test]
fn migration_does_not_stop_receiver_thread_counter() {
    let _turn = TURN.lock().unwrap();
    let (mut measurement, outcome) = std::thread::spawn(|| {
        let outcome = ResultMeasurement::default();
        let mut measurement = MeasurementCallback::default();
        drop(measurement.before_of_process(&outcome, false));
        (measurement, outcome)
    })
    .join()
    .unwrap();

    // the previous thread has already finished; its tls cannot be cleaned up from this thread.
    assert!(!outcome.error_measurement.load(Ordering::Acquire));
    let guard_foreign = start_count_thread().unwrap();
    finish_work(&mut measurement, &outcome);
    let reservations_foreign = Some(guard_foreign.complete());

    assert!(outcome.measurement_finished.load(Ordering::Acquire));
    assert!(outcome.error_measurement.load(Ordering::Acquire));
    assert_eq!(reservations_foreign, Some(0));
}

#[test]
fn intermediate_migration_skips_return_to_initial_thread() {
    let _turn = TURN.lock().unwrap();
    let outcome = ResultMeasurement::default();
    let mut measurement = MeasurementCallback::default();
    drop(measurement.before_of_process(&outcome, false));

    let (mut measurement, outcome, reservations_foreign) = std::thread::spawn(move || {
        let guard_foreign = start_count_thread().unwrap();
        drop(measurement.before_of_process(&outcome, false));
        let reservations_foreign = Some(guard_foreign.complete());
        (measurement, outcome, reservations_foreign)
    })
    .join()
    .unwrap();

    // closing on the initial thread does not make valid a measurement that skipped another thread.
    drop(measurement.before_of_process(&outcome, false));
    drop(measurement.before_of_process(&outcome, false));

    assert!(outcome.measurement_finished.load(Ordering::Acquire));
    assert!(outcome.error_measurement.load(Ordering::Acquire));
    assert_eq!(reservations_foreign, Some(0));
    assert!(start_count_thread().is_some());
}

#[test]
fn callback_panic_closes_interval_and_allows_next_callback() {
    let _turn = TURN.lock().unwrap();
    let outcome = ResultMeasurement::default();
    let mut measurement = MeasurementCallback::default();
    let error = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = measurement.before_of_process(&outcome, false);
        panic!("fallo simulado después de iniciar la medición");
    }));
    assert!(error.is_err());
    let guard = start_count_thread().unwrap();
    assert_eq!(guard.complete(), 0);
}

#[test]
fn panic_before_next_callback_closes_interval() {
    let _turn = TURN.lock().unwrap();
    let outcome = ResultMeasurement::default();
    let mut measurement = MeasurementCallback::default();
    drop(measurement.before_of_process(&outcome, false));
    let error = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = measurement.guard_unwind();
        panic!("fallo previo a atender medición");
    }));
    assert!(error.is_err());
    assert_eq!(start_count_thread().unwrap().complete(), 0);
}
