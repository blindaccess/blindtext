#![cfg(test)]

use super::*;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

type Batch = Result<Vec<EventInputRaw>, ErrorReadingInput>;
type Emptying = Result<ResultEmptyingVirtual, ErrorEmptyingVirtual>;

#[derive(Default)]
struct Record {
    lots: VecDeque<Batch>,
    emptied: VecDeque<Emptying>,
    keycaps: Vec<(u16, StateKeyVirtual)>,
    closures: Vec<&'static str>,
    readings: usize,
    writes: usize,
    pending: bool,
    failure_queued: bool,
}
struct InputTest(Rc<RefCell<Record>>);
struct OutputTest(Rc<RefCell<Record>>);

impl Input for InputTest {
    fn read_from(&mut self, destination: &mut [EventInputRaw]) -> Result<usize, ErrorReadingInput> {
        let mut registration = self.0.borrow_mut();
        registration.readings += 1;
        let batch = registration
            .lots
            .pop_front()
            .unwrap_or(Err(ErrorReadingInput::Platform(Errno::AGAIN)))?;
        assert!(batch.len() <= destination.len());
        destination[..batch.len()].copy_from_slice(&batch);
        Ok(batch.len())
    }
}
impl Drop for InputTest {
    fn drop(&mut self) {
        self.0.borrow_mut().closures.push("entrada");
    }
}
impl Output for OutputTest {
    fn enqueue(&mut self, source_code: u16, current_status: StateKeyVirtual) -> Result<(), Errno> {
        let mut registration = self.0.borrow_mut();
        assert!(!registration.pending, "se reemplazó un sufijo sin terminar");
        if registration.failure_queued {
            return Err(Errno::INVAL);
        }
        registration.keycaps.push((source_code, current_status));
        registration.pending = true;
        Ok(())
    }
    fn clear_out(&mut self) -> Emptying {
        let mut registration = self.0.borrow_mut();
        registration.writes += 1;
        let outcome = registration
            .emptied
            .pop_front()
            .unwrap_or(Ok(ResultEmptyingVirtual::CompleteItem));
        if outcome == Ok(ResultEmptyingVirtual::CompleteItem) {
            registration.pending = false;
        }
        outcome
    }
    fn has_pending(&self) -> bool {
        self.0.borrow().pending
    }
}
impl Drop for OutputTest {
    fn drop(&mut self) {
        self.0.borrow_mut().closures.push("salida");
    }
}

fn key_button(source_code: u16, input_value: i32) -> EventInputRaw {
    EventInputRaw {
        value_type: 1,
        source_code,
        input_value,
        ..EventInputRaw::default()
    }
}
fn engine(
    lots: Vec<Batch>,
    screen_reader: &[u16],
) -> (Engine<InputTest, OutputTest>, Rc<RefCell<Record>>) {
    let registration = Rc::new(RefCell::new(Record {
        lots: lots.into(),
        ..Record::default()
    }));
    let resources = Resources {
        output_result: OutputTest(Rc::clone(&registration)),
        input_entry: InputTest(Rc::clone(&registration)),
    };
    (
        Engine::new_item(
            resources,
            PolicyReinjection::new_instance(screen_reader).unwrap(),
        ),
        registration,
    )
}
fn until_without_data(engine: &mut Engine<InputTest, OutputTest>) {
    for _ in 0..256 {
        if engine.move_ahead().unwrap() == ProgressReinjection::WithoutData {
            return;
        }
    }
    panic!("el motor no devolvió control sin datos");
}

#[test]
fn policy_rejects_zero_out_of_range_values_and_duplicates() {
    for codes in [&[0][..], &[768][..], &[30, 30][..]] {
        assert!(matches!(
            PolicyReinjection::new_instance(codes),
            Err(ErrorReinjection::CodePolicyInvalid { .. })
        ));
    }
    assert!(PolicyReinjection::new_instance(&[]).is_ok());
    assert!(PolicyReinjection::new_instance(&[1, 767]).is_ok());
}

#[test]
fn preserves_order_repeat_and_modifier_while_suppressing_reader_cycle() {
    let events = [
        key_button(30, 1),
        key_button(42, 1),
        key_button(48, 1),
        key_button(30, 2),
        key_button(48, 2),
        key_button(30, 0),
        key_button(48, 0),
        key_button(42, 0),
    ];
    // Two reads: the retained decision survives the batch change.
    let (mut engine, registration) = engine(
        vec![Ok(events[..4].to_vec()), Ok(events[4..].to_vec())],
        &[30],
    );
    until_without_data(&mut engine);
    assert_eq!(
        registration.borrow().keycaps,
        [
            (42, StateKeyVirtual::PressedKey),
            (48, StateKeyVirtual::PressedKey),
            (48, StateKeyVirtual::Repeated),
            (48, StateKeyVirtual::ReleasedResource),
            (42, StateKeyVirtual::ReleasedResource)
        ]
    );
    assert_eq!(registration.borrow().readings, 3);
}

#[test]
fn partial_eagain_eintr_writes_keep_suffix_without_requeue_or_read() {
    let (mut engine, registration) =
        engine(vec![Ok(vec![key_button(48, 1), key_button(48, 0)])], &[]);
    registration.borrow_mut().emptied.extend([
        Ok(ResultEmptyingVirtual::Pending),
        Err(ErrorEmptyingVirtual::Platform(Errno::AGAIN)),
        Err(ErrorEmptyingVirtual::Platform(Errno::INTR)),
        Ok(ResultEmptyingVirtual::CompleteItem),
    ]);
    assert_eq!(engine.move_ahead(), Ok(ProgressReinjection::IAdvanced)); // Leer.
    assert_eq!(engine.move_ahead(), Ok(ProgressReinjection::IAdvanced)); // Encolar.
    for _ in 0..3 {
        assert_eq!(engine.move_ahead(), Ok(ProgressReinjection::OutputPending));
        assert_eq!(registration.borrow().readings, 1);
        assert_eq!(registration.borrow().keycaps.len(), 1);
    }
    assert_eq!(engine.move_ahead(), Ok(ProgressReinjection::IAdvanced));
    until_without_data(&mut engine);
    assert_eq!(
        registration.borrow().keycaps,
        [
            (48, StateKeyVirtual::PressedKey),
            (48, StateKeyVirtual::ReleasedResource)
        ]
    );
    assert_eq!(registration.borrow().writes, 5);
}

#[test]
fn interrupted_read_without_data_does_not_close_capture() {
    let (mut engine, registration) =
        engine(vec![Err(ErrorReadingInput::Platform(Errno::INTR))], &[]);
    assert_eq!(engine.move_ahead(), Ok(ProgressReinjection::Halted));
    assert_eq!(engine.move_ahead(), Ok(ProgressReinjection::WithoutData));
    assert_eq!(registration.borrow().closures.len(), 0);
}

#[test]
fn syn_dropped_closes_before_batch_remainder_without_resetting() {
    let lost = EventInputRaw {
        value_type: 0,
        source_code: 3,
        ..EventInputRaw::default()
    };
    let (mut engine, registration) = engine(vec![Ok(vec![lost, key_button(48, 1)])], &[]);
    engine.move_ahead().unwrap();
    assert_eq!(engine.move_ahead(), Err(ErrorReinjection::StreamLost));
    assert_eq!(registration.borrow().closures, ["salida", "entrada"]);
    assert_eq!(registration.borrow().keycaps.len(), 0);
    assert_eq!(engine.move_ahead(), Err(ErrorReinjection::ClosedItem));
    assert_eq!(registration.borrow().readings, 1);
}

#[test]
fn orphan_sequences_double_press_and_invalid_values_terminate() {
    for events in [
        vec![key_button(48, 2)],
        vec![key_button(48, 0)],
        vec![key_button(48, -1)],
        vec![key_button(48, 3)],
        vec![key_button(48, 1), key_button(48, 1)],
    ] {
        let (mut engine, registration) = engine(vec![Ok(events)], &[]);
        let mut failure = None;
        for _ in 0..8 {
            if let Err(error) = engine.move_ahead() {
                failure = Some(error);
                break;
            }
        }
        assert!(matches!(
            failure,
            Some(ErrorReinjection::KeyInvalidates { .. })
        ));
        assert_eq!(registration.borrow().closures, ["salida", "entrada"]);
    }
}

#[test]
fn only_explicit_metadata_is_ignored_and_foreign_types_rejected() {
    for (value_type, source_code) in [(2, 0), (0, 1), (1, 0), (1, 768)] {
        let (mut engine, registration) = self::engine(
            vec![Ok(vec![EventInputRaw {
                value_type,
                source_code,
                ..EventInputRaw::default()
            }])],
            &[],
        );
        engine.move_ahead().unwrap();
        assert_eq!(
            engine.move_ahead(),
            Err(ErrorReinjection::EventNoAdmitted {
                value_type,
                source_code
            })
        );
        assert_eq!(registration.borrow().closures, ["salida", "entrada"]);
    }
}

#[test]
fn read_end_and_fragment_failures_trigger_immediate_removal() {
    for error in [
        ErrorReadingInput::End,
        ErrorReadingInput::ReadingIncomplete { bytes: 25 },
        ErrorReadingInput::Platform(Errno::NODEV),
    ] {
        let (mut engine, registration) = engine(vec![Err(error)], &[]);
        assert_eq!(engine.move_ahead(), Err(ErrorReinjection::Reading(error)));
        assert_eq!(registration.borrow().closures, ["salida", "entrada"]);
    }
}

#[test]
fn permanent_failure_after_partial_press_sends_no_release_and_does_not_retry() {
    let (mut engine, registration) =
        engine(vec![Ok(vec![key_button(48, 1), key_button(48, 0)])], &[]);
    let error = ErrorEmptyingVirtual::Platform(Errno::NODEV);
    registration
        .borrow_mut()
        .emptied
        .extend([Ok(ResultEmptyingVirtual::Pending), Err(error)]);
    engine.move_ahead().unwrap();
    engine.move_ahead().unwrap();
    assert_eq!(engine.move_ahead(), Ok(ProgressReinjection::OutputPending));
    assert_eq!(engine.move_ahead(), Err(ErrorReinjection::Writing(error)));
    assert_eq!(registration.borrow().keycaps.len(), 1);
    assert_eq!(registration.borrow().closures, ["salida", "entrada"]);
    assert_eq!(engine.move_ahead(), Err(ErrorReinjection::ClosedItem));
    assert_eq!(registration.borrow().writes, 2);
}

#[test]
fn rejected_enqueue_closes_without_writing() {
    let (mut engine, registration) = engine(vec![Ok(vec![key_button(48, 1)])], &[]);
    registration.borrow_mut().failure_queued = true;
    engine.move_ahead().unwrap();
    assert_eq!(
        engine.move_ahead(),
        Err(ErrorReinjection::Queued(Errno::INVAL))
    );
    assert_eq!(registration.borrow().writes, 0);
    assert_eq!(registration.borrow().closures, ["salida", "entrada"]);
}

#[test]
fn close_and_drop_remove_once_even_with_pending_key() {
    for shutdown_explicit in [false, true] {
        let (mut engine, registration) = engine(vec![Ok(vec![key_button(48, 1)])], &[]);
        engine.move_ahead().unwrap();
        engine.move_ahead().unwrap();
        if shutdown_explicit {
            engine.shut();
            engine.shut();
            assert_eq!(engine.move_ahead(), Err(ErrorReinjection::ClosedItem));
        }
        drop(engine);
        assert_eq!(registration.borrow().closures, ["salida", "entrada"]);
        assert_eq!(registration.borrow().writes, 0);
    }
}

#[test]
fn led_rep_metadata_preserves_next_key_and_its_cycle() {
    let mut events = vec![EventInputRaw::default()];
    for (value_type, source_code) in [(4, 4), (17, 0), (20, 0), (17, 1), (20, 1)] {
        events.push(EventInputRaw {
            value_type,
            source_code,
            input_value: 123,
            ..EventInputRaw::default()
        });
    }
    events.push(key_button(48, 1));
    events.push(EventInputRaw {
        value_type: 17,
        source_code: 0,
        input_value: 0,
        ..EventInputRaw::default()
    });
    events.push(key_button(48, 2));
    events.push(EventInputRaw {
        value_type: 20,
        source_code: 1,
        input_value: 30,
        ..EventInputRaw::default()
    });
    events.push(key_button(48, 0));
    let (mut engine, registration) = engine(vec![Ok(events)], &[]);
    until_without_data(&mut engine);
    assert_eq!(
        registration.borrow().keycaps,
        [
            (48, StateKeyVirtual::PressedKey),
            (48, StateKeyVirtual::Repeated),
            (48, StateKeyVirtual::ReleasedResource),
        ]
    );
    assert_eq!(registration.borrow().closures.len(), 0);
    assert_eq!(registration.borrow().readings, 2);
}
