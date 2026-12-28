#![cfg(test)]
#![allow(clippy::unwrap_used)]

use super::*;
use std::cell::{Cell, RefCell};
use std::io::Read;
use std::os::unix::net::UnixStream;
use std::rc::Rc;

fn options(policy: PolicyCutoffKeyboard, codes: &[u16]) -> Options {
    ConfigurationCutoffPassive::activated(u32::MAX, policy, codes)
        .unwrap()
        .active
        .unwrap()
}
fn key_button(source_code: u16, input_value: i32) -> EventInputRaw {
    EventInputRaw {
        value_type: 1,
        source_code,
        input_value,
        ..EventInputRaw::default()
    }
}
struct InputTest {
    _descriptor: UnixStream,
    outcome: Result<usize, ErrorReadingInput>,
    events: [EventInputRaw; MAX_EVENTS_INPUT],
    calls: Rc<Cell<usize>>,
}
impl Input for InputTest {
    fn read_from(&mut self, destination: &mut [EventInputRaw]) -> Result<usize, ErrorReadingInput> {
        self.calls.set(self.calls.get() + 1);
        let quantity = self.outcome?;
        destination[..quantity].copy_from_slice(&self.events[..quantity]);
        Ok(quantity)
    }
}
fn engine(
    events: &[EventInputRaw],
    outcome: Result<usize, ErrorReadingInput>,
    policy: PolicyCutoffKeyboard,
    codes: &[u16],
) -> (Engine<InputTest>, UnixStream, Rc<Cell<usize>>) {
    let (descriptor, witness) = UnixStream::pair().unwrap();
    witness.set_nonblocking(true).unwrap();
    let calls = Rc::new(Cell::new(0));
    let mut input_entry = InputTest {
        _descriptor: descriptor,
        outcome,
        events: [EventInputRaw::default(); MAX_EVENTS_INPUT],
        calls: Rc::clone(&calls),
    };
    input_entry.events[..events.len()].copy_from_slice(events);
    (
        Engine::new_item(input_entry, options(policy, codes)),
        witness,
        calls,
    )
}
struct Control<'a> {
    trace: &'a RefCell<Vec<u8>>,
    step: u8,
    faults: &'a [Option<u8>],
    call: Cell<usize>,
}
impl CutoffImmediate for Control<'_> {
    type Error = u8;
    fn cut_off(&self) -> Result<(), u8> {
        self.trace.borrow_mut().push(self.step);
        let call = self.call.replace(self.call.get() + 1);
        self.faults.get(call).copied().flatten().map_or(Ok(()), Err)
    }
}
fn controls(trace: &RefCell<Vec<u8>>) -> (Control<'_>, Control<'_>) {
    (
        Control {
            trace,
            step: 2,
            faults: &[],
            call: Cell::new(0),
        },
        Control {
            trace,
            step: 1,
            faults: &[],
            call: Cell::new(0),
        },
    )
}

#[test]
fn disabled_state_does_not_open_and_enabled_state_transfers_explicit_index() {
    let calls = Cell::new(0);
    let off = ReaderPassiveCutoff::open_with(ConfigurationCutoffPassive::default(), |_| {
        calls.set(calls.get() + 1);
        Err(Errno::NOTTY)
    })
    .unwrap();
    assert!(off.is_none());
    assert_eq!(calls.get(), 0);
    let active =
        ConfigurationCutoffPassive::activated(u32::MAX, PolicyCutoffKeyboard::AnyKeystroke, &[])
            .unwrap();
    let outcome = ReaderPassiveCutoff::open_with(active, |item_index| {
        assert_eq!(item_index, u32::MAX);
        Err(Errno::NOTTY)
    });
    assert!(matches!(
        outcome,
        Err(ErrorOpeningCutoffPassive::Platform(Errno::NOTTY))
    ));
}
#[test]
fn validates_explicit_control_and_rejects_reserved_zero() {
    assert!(
        ConfigurationCutoffPassive::activated(
            0,
            PolicyCutoffKeyboard::OnlyControl,
            &[1, 63, 64, 767]
        )
        .is_ok()
    );
    for (codes, anticipated) in [
        (
            &[][..],
            ErrorConfigurationCutoffPassive::ControlWithoutCodes,
        ),
        (
            &[0][..],
            ErrorConfigurationCutoffPassive::CodeOutsideOfRange,
        ),
        (
            &[768][..],
            ErrorConfigurationCutoffPassive::CodeOutsideOfRange,
        ),
        (&[1, 1][..], ErrorConfigurationCutoffPassive::CodeDuplicate),
    ] {
        assert!(
            matches!(ConfigurationCutoffPassive::activated(0, PolicyCutoffKeyboard::OnlyControl, codes), Err(error) if error == anticipated)
        );
    }
    let mapping = options(PolicyCutoffKeyboard::OnlyControl, &[1, 63, 64, 767]);
    for source_code in [1, 63, 64, 767] {
        assert_eq!(classify(key_button(source_code, 1), &mapping), Ok(true));
        assert_eq!(classify(key_button(source_code, 2), &mapping), Ok(true));
        assert_eq!(classify(key_button(source_code, 0), &mapping), Ok(false));
    }
    assert_eq!(classify(key_button(65, 1), &mapping), Ok(false));
}
#[test]
fn rejects_the_policy_that_needs_to_know_the_modifiers() {
    let policy = PolicyCutoffKeyboard::AnyKeystrokeExceptModifiers;
    assert!(matches!(
        ConfigurationCutoffPassive::activated(0, policy, &[29]),
        Err(ErrorConfigurationCutoffPassive::ModifiersUnclassified)
    ));
}
#[test]
fn cut_policy_stops_press_and_repeat_but_not_release() {
    let events = [
        key_button(30, 1),
        key_button(30, 2),
        key_button(30, 0),
        key_button(48, 1),
        key_button(48, 0),
        EventInputRaw::default(),
        EventInputRaw {
            value_type: 4,
            source_code: 4,
            input_value: -1,
            ..EventInputRaw::default()
        },
    ];
    for (policy, expected_values) in [
        (PolicyCutoffKeyboard::AnyKeystroke, 3),
        (PolicyCutoffKeyboard::OnlyControl, 2),
    ] {
        let (mut engine, _witness, calls) = engine(&events, Ok(events.len()), policy, &[30]);
        let trace = RefCell::new(Vec::new());
        let (voice, audio) = controls(&trace);
        let report = engine.manage(&voice, &audio);
        assert_eq!(report.current_status(), StateAttentionPassive::Dataset);
        assert_eq!(report.events_read(), events.len());
        assert_eq!(report.events_processed(), events.len());
        assert_eq!(report.cuts(), expected_values);
        assert_eq!(report.results().count(), expected_values);
        assert!(report.results().all(Result::is_ok));
        assert_eq!(*trace.borrow(), [1, 2].repeat(expected_values));
        assert_eq!(calls.get(), 1);
    }
}
#[test]
fn terminal_failure_preserves_prior_errors_and_closes_before_returning() {
    let events = [
        key_button(30, 1),
        key_button(30, 0),
        key_button(31, 2),
        key_button(48, 1),
        event_raw(0, 3, 0),
        key_button(29, 1),
    ];
    let (mut engine, mut witness, calls) = engine(
        &events,
        Ok(events.len()),
        PolicyCutoffKeyboard::AnyKeystroke,
        &[],
    );
    let trace = RefCell::new(Vec::new());
    let (voice, audio) = controls_with_errors(&trace);
    let report = engine.manage(&voice, &audio);
    assert_eq!(
        report.current_status(),
        StateAttentionPassive::Completed(CauseEndPassive::StreamLost)
    );
    assert_eq!(
        (
            report.events_read(),
            report.events_processed(),
            report.cuts()
        ),
        (6, 4, 3)
    );
    check_errors_of_prefix(&report);
    assert_eq!(*trace.borrow(), [1, 2, 1, 2, 1, 2]);
    assert!(engine.input_entry.is_none());
    // The failure is injected; the real socket only proves ownership and closing of the FD.
    assert_eq!(witness.read(&mut [0_u8; 1]).unwrap(), 0);
    assert_eq!(
        engine.manage(&voice, &audio).current_status(),
        StateAttentionPassive::Completed(CauseEndPassive::ClosedItem)
    );
    assert_eq!(calls.get(), 1);
    engine.shut();
}
#[test]
fn terminal_and_transient_read_errors_are_distinguished() {
    let trace = RefCell::new(Vec::new());
    let (voice, audio) = controls(&trace);
    for error in [
        ErrorReadingInput::Platform(Errno::AGAIN),
        ErrorReadingInput::Platform(Errno::INTR),
        ErrorReadingInput::Platform(Errno::IO),
        ErrorReadingInput::Platform(Errno::NODEV),
        ErrorReadingInput::End,
        ErrorReadingInput::ReadingIncomplete { bytes: 25 },
    ] {
        let (mut engine, mut witness, calls) =
            engine(&[], Err(error), PolicyCutoffKeyboard::AnyKeystroke, &[]);
        let report = engine.manage(&voice, &audio);
        let transient = match error {
            ErrorReadingInput::Platform(Errno::AGAIN) => Some(StateAttentionPassive::WithoutData),
            ErrorReadingInput::Platform(Errno::INTR) => Some(StateAttentionPassive::Halted),
            _ => None,
        };
        assert_eq!(
            report.current_status(),
            transient.unwrap_or(StateAttentionPassive::Completed(CauseEndPassive::Reading(
                error
            )))
        );
        assert_eq!((report.events_read(), report.cuts()), (0, 0));
        assert_eq!(engine.input_entry.is_some(), transient.is_some());
        assert_eq!(calls.get(), 1);
        engine.shut();
        engine.shut();
        assert_eq!(witness.read(&mut [0_u8; 1]).unwrap(), 0);
    }
    assert!(trace.borrow().is_empty());
}
#[test]
fn terminal_invalid_input_preserves_suffix_and_prefix_cutoff() {
    for (bad_value, cause) in [
        (key_button(768, 1), CauseEndPassive::KeyInvalidates),
        (key_button(0, 1), CauseEndPassive::KeyInvalidates),
        (key_button(30, -1), CauseEndPassive::KeyInvalidates),
        (key_button(767, 3), CauseEndPassive::KeyInvalidates),
    ] {
        let events = [key_button(30, 1), bad_value, key_button(31, 1)];
        let (mut engine, _witness, _) =
            engine(&events, Ok(3), PolicyCutoffKeyboard::AnyKeystroke, &[]);
        let trace = RefCell::new(Vec::new());
        let (voice, audio) = controls(&trace);
        let report = engine.manage(&voice, &audio);
        assert_eq!(
            report.current_status(),
            StateAttentionPassive::Completed(cause)
        );
        assert_eq!(
            (
                report.events_read(),
                report.events_processed(),
                report.cuts()
            ),
            (3, 1, 1)
        );
        assert_eq!(*trace.borrow(), [1, 2]);
        assert!(engine.input_entry.is_none());
    }
}

#[test]
fn maximum_batch_returns_all_64_results_in_one_read() {
    let events = [key_button(30, 1); MAX_EVENTS_INPUT];
    let (mut engine, _witness, calls) = engine(
        &events,
        Ok(events.len()),
        PolicyCutoffKeyboard::AnyKeystroke,
        &[],
    );
    let trace = RefCell::new(Vec::new());
    let (voice, audio) = controls(&trace);
    let report = engine.manage(&voice, &audio);
    assert_eq!(report.events_read(), MAX_EVENTS_INPUT);
    assert_eq!(report.events_processed(), MAX_EVENTS_INPUT);
    assert_eq!(report.cuts(), MAX_EVENTS_INPUT);
    assert_eq!(report.results().count(), MAX_EVENTS_INPUT);
    assert!(report.results().all(Result::is_ok));
    assert_eq!(*trace.borrow(), [1, 2].repeat(MAX_EVENTS_INPUT));
    assert_eq!(calls.get(), 1);
}

fn event_raw(value_type: u16, source_code: u16, input_value: i32) -> EventInputRaw {
    EventInputRaw {
        value_type,
        source_code,
        input_value,
        ..EventInputRaw::default()
    }
}

#[test]
fn metadata_does_not_cut_or_close_and_preserves_following_keys() {
    let auxiliary_data = [17, 20, 4, 2].map(|value_type| event_raw(value_type, 0, -1));
    let (mut engine, mut witness, calls) = engine(
        &auxiliary_data,
        Ok(auxiliary_data.len()),
        PolicyCutoffKeyboard::AnyKeystroke,
        &[],
    );
    let trace = RefCell::new(Vec::new());
    let (voice, audio) = controls(&trace);
    let report = engine.manage(&voice, &audio);
    assert_eq!(report.current_status(), StateAttentionPassive::Dataset);
    assert_eq!(report.events_processed(), auxiliary_data.len());
    assert_eq!(report.cuts(), 0);
    assert_eq!(report.results().count(), 0);
    assert!(trace.borrow().is_empty());
    let events = [
        key_button(30, 1),
        auxiliary_data[0],
        auxiliary_data[1],
        key_button(30, 0),
        auxiliary_data[2],
        auxiliary_data[3],
        key_button(31, 2),
    ];
    prepare_batch(&mut engine, &events);
    let report = engine.manage(&voice, &audio);
    assert_eq!(report.current_status(), StateAttentionPassive::Dataset);
    assert_eq!(report.events_read(), events.len());
    assert_eq!(report.events_processed(), events.len());
    assert_eq!(report.cuts(), 2);
    assert!(report.results().all(Result::is_ok));
    assert_eq!(*trace.borrow(), [1, 2, 1, 2]);
    assert_eq!(calls.get(), 2);
    assert!(engine.input_entry.is_some());
    assert_eq!(
        witness.read(&mut [0]).unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

fn check_errors_of_prefix(report: &ReportCutoffPassive<u8, u8>) {
    let expected_values = [
        Err(ErrorCutoff {
            voice: Some(21),
            audio: Some(11),
        }),
        Err(ErrorCutoff {
            voice: Some(22),
            audio: None,
        }),
        Err(ErrorCutoff {
            voice: None,
            audio: Some(13),
        }),
    ];
    assert!(report.results().eq(expected_values.iter()));
}

fn controls_with_errors(trace: &RefCell<Vec<u8>>) -> (Control<'_>, Control<'_>) {
    let voice = Control {
        trace,
        step: 2,
        faults: &[Some(21), Some(22), None],
        call: Cell::new(0),
    };
    let audio = Control {
        trace,
        step: 1,
        faults: &[Some(11), None, Some(13)],
        call: Cell::new(0),
    };
    (voice, audio)
}

fn prepare_batch(engine: &mut Engine<InputTest>, events: &[EventInputRaw]) {
    let input_entry = engine.input_entry.as_mut().unwrap();
    input_entry.events[..events.len()].copy_from_slice(events);
    input_entry.outcome = Ok(events.len());
}
