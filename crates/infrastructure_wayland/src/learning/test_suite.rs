#![allow(clippy::unwrap_used)]

use super::*;
use crate::keyboard::EventKeyboard;
use crate::modifiers::{ProfileKeyboard, prepare_modifiers_reader};
use crate::shortcut_table::{AssociationShortcut, TableShortcuts};
use crate::{OperationControlKeyboard, StateCaptureKeyboard, StateControlKeyboard, StateShortcuts};

const ASSOCIATIONS: [AssociationShortcut; 2] = [
    AssociationShortcut {
        operation_mode: OperatingMode::Focus,
        symbol: 97,
        modifiers_virtual: 1,
        state_xkb: 0,
        reader_command: ReaderCommand::GoToTheCharacterNext,
    },
    AssociationShortcut {
        operation_mode: OperatingMode::Navigation,
        symbol: 97,
        modifiers_virtual: 1,
        state_xkb: 0,
        reader_command: ReaderCommand::GoTOTheWordNext,
    },
];

fn processor(operation_mode: OperatingMode) -> ProcessorShortcuts<'static> {
    ProcessorShortcuts::new_item(
        TableShortcuts::new_instance(&ASSOCIATIONS).unwrap(),
        prepare_modifiers_reader(ProfileKeyboard::Desktop, true, &[]).unwrap(),
        operation_mode,
    )
}

fn input_event(symbol: u32, source_code: u16, released_resource: bool) -> EventKeyboard {
    EventKeyboard {
        symbol,
        source_code,
        released_resource,
        current_status: 0,
        unichar: symbol,
    }
}

fn confirmation(captured_item: bool) -> StateControlKeyboard {
    StateControlKeyboard {
        shortcuts: StateShortcuts {
            limit_pending: None,
            in_flight: false,
            sent_items: 1,
            confirmed_items: 1,
        },
        capture: StateCaptureKeyboard {
            confirmed_item: captured_item,
            goal: captured_item,
            in_flight: false,
        },
        capture_expired: false,
        shutdown_capture: None,
        in_flight: None,
        sent_items: 1,
        confirmed_items: 1,
    }
}

fn active_state() -> CycleLearning {
    let mut cycle = CycleLearning::new_item();
    cycle.enter().unwrap();
    cycle.confirm(confirmation(true));
    cycle
}

#[test]
fn only_current_confirmation_enables_learning() {
    let mut cycle = CycleLearning::new_item();
    cycle.enter().unwrap();
    let mut pending = confirmation(false);
    pending.capture.goal = true;
    cycle.confirm(pending);
    assert_eq!(cycle.current_status, StateLearning::Requesting);
    let mut in_flight = confirmation(true);
    in_flight.capture.in_flight = true;
    cycle.confirm(in_flight);
    assert_eq!(cycle.current_status, StateLearning::Requesting);
    let mut expired_deadline = confirmation(true);
    expired_deadline.capture_expired = true;
    cycle.confirm(expired_deadline);
    assert_eq!(cycle.current_status, StateLearning::Requesting);
    cycle.confirm(confirmation(true));
    assert_eq!(cycle.current_status, StateLearning::ActiveState);
}

#[test]
fn describes_same_association_in_source_mode() {
    for (operation_mode, reader_command) in [
        (OperatingMode::Focus, ReaderCommand::GoToTheCharacterNext),
        (OperatingMode::Navigation, ReaderCommand::GoTOTheWordNext),
    ] {
        let mut cycle = active_state();
        let mut processor = processor(operation_mode);
        cycle
            .interpretar(&mut processor, input_event(0xff63, 110, false))
            .unwrap();
        let decision = cycle
            .interpretar(&mut processor, input_event(97, 30, false))
            .unwrap();
        assert_eq!(decision, DecisionLearning::Describe(Some(reader_command)));
        assert_eq!(processor.operation_mode(), operation_mode);
    }
}

#[test]
fn normal_and_requesting_states_never_return_commands() {
    let mut cycle = CycleLearning::new_item();
    let mut processor = processor(OperatingMode::Focus);
    for submit_request in [false, true] {
        if submit_request {
            cycle.enter().unwrap();
        }
        for input_event in [
            input_event(0xff63, 110, false),
            input_event(97, 30, false),
            input_event(97, 30, true),
            input_event(0xff63, 110, true),
        ] {
            let decision = cycle.interpretar(&mut processor, input_event).unwrap();
            assert_eq!(decision, DecisionLearning::WithoutDescription);
        }
    }
}

#[test]
fn unbound_key_is_described_once_per_physical_pair() {
    let mut cycle = active_state();
    let mut processor = processor(OperatingMode::Focus);
    let press = input_event(98, 48, false);
    let starting = cycle.interpretar(&mut processor, press).unwrap();
    assert_eq!(starting, DecisionLearning::Describe(None));
    let repeated_instance = cycle.interpretar(&mut processor, press).unwrap();
    assert_eq!(repeated_instance, DecisionLearning::WithoutDescription);
    let released_resource = cycle
        .interpretar(&mut processor, input_event(66, 48, true))
        .unwrap();
    assert_eq!(released_resource, DecisionLearning::WithoutDescription);
    let following = cycle.interpretar(&mut processor, press).unwrap();
    assert_eq!(following, DecisionLearning::Describe(None));
}

#[test]
fn control_escape_waits_for_all_observed_releases() {
    let mut cycle = active_state();
    let mut processor = processor(OperatingMode::Focus);
    cycle
        .interpretar(&mut processor, input_event(0xffe3, 29, false))
        .unwrap();
    cycle
        .interpretar(&mut processor, input_event(97, 30, false))
        .unwrap();
    let escape = cycle
        .interpretar(&mut processor, input_event(0xff1b, 1, false))
        .unwrap();
    assert_eq!(escape, DecisionLearning::OutputRequested);
    assert!(!cycle.must_release());
    cycle
        .interpretar(&mut processor, input_event(0xff1b, 1, true))
        .unwrap();
    assert!(!cycle.must_release());
    cycle
        .interpretar(&mut processor, input_event(97, 30, true))
        .unwrap();
    assert!(!cycle.must_release());
    cycle
        .interpretar(&mut processor, input_event(0xffe3, 29, true))
        .unwrap();
    assert!(cycle.must_release());
    assert_eq!(cycle.current_status, StateLearning::Exiting);
}

#[test]
fn output_waits_for_alias_and_key_press_before_entry() {
    let mut cycle = CycleLearning::new_item();
    let mut processor = processor(OperatingMode::Focus);
    cycle
        .interpretar(&mut processor, input_event(0xff63, 110, false))
        .unwrap();
    cycle
        .interpretar(&mut processor, input_event(0xff9e, 82, false))
        .unwrap();
    cycle.enter().unwrap();
    cycle.confirm(confirmation(true));
    cycle.request_output().unwrap();
    cycle
        .interpretar(&mut processor, input_event(0xffe5, 110, true))
        .unwrap();
    assert!(!cycle.must_release());
    assert_eq!(processor.current_items(), 1);
    cycle
        .interpretar(&mut processor, input_event(0xffe5, 82, true))
        .unwrap();
    assert!(cycle.must_release());
    assert_eq!(processor.current_items(), 0);
}

#[test]
fn input_and_output_can_repeat_only_after_confirmation() {
    let mut cycle = active_state();
    assert!(cycle.enter().is_err());
    cycle.request_output().unwrap();
    cycle.request_output().unwrap();
    cycle.confirm(confirmation(false));
    assert_eq!(cycle.current_status, StateLearning::Exiting);
    cycle.release_scheduled = true;
    cycle.confirm(confirmation(true));
    assert_eq!(cycle.current_status, StateLearning::Exiting);
    cycle.confirm(confirmation(false));
    assert_eq!(cycle.current_status, StateLearning::Normal);
    cycle.enter().unwrap();
    assert!(!cycle.release_scheduled);
    cycle.confirm(confirmation(true));
    assert_eq!(cycle.current_status, StateLearning::ActiveState);
}

#[test]
fn renewal_uses_injected_clock_and_continues_during_output() {
    let mut cycle = active_state();
    let currently = Instant::now();
    let control = confirmation(true);
    assert!(cycle.renew_now(control, currently));
    cycle.renewed(currently).unwrap();
    assert!(!cycle.renew_now(control, currently + Duration::from_millis(999)));
    cycle.request_output().unwrap();
    assert!(cycle.renew_now(control, currently + Duration::from_secs(1)));
    cycle.release_scheduled = true;
    cycle.confirm(confirmation(false));
    assert_eq!(cycle.renew, None);
    assert!(!cycle.renew_now(confirmation(false), currently));
}

#[test]
fn renews_in_flight_grab_without_faking_confirmation() {
    let mut cycle = CycleLearning::new_item();
    cycle.enter().unwrap();
    let mut control = confirmation(false);
    control.capture.in_flight = true;
    control.in_flight = Some(OperationControlKeyboard::CaptureTotal(true));
    assert!(cycle.renew_now(control, Instant::now()));
    cycle.confirm(control);
    assert_eq!(cycle.current_status, StateLearning::Requesting);
}

#[test]
fn missing_capacity_or_code_does_not_create_false_idle() {
    let mut cycle = active_state();
    let mut processor = processor(OperatingMode::Focus);
    for source_code in 1..=32 {
        cycle
            .interpretar(&mut processor, input_event(97, source_code, false))
            .unwrap();
    }
    let error = cycle.interpretar(&mut processor, input_event(98, 33, false));
    assert!(matches!(error, Err(CauseLearning::CapacityPressures)));
    let error = cycle.interpretar(&mut processor, input_event(97, 0, true));
    assert!(matches!(error, Err(CauseLearning::CodeAbsent)));
    cycle.request_output().unwrap();
    assert!(!cycle.must_release());
    for source_code in 1..=32 {
        cycle
            .interpretar(&mut processor, input_event(97, source_code, true))
            .unwrap();
    }
    assert!(cycle.must_release());
}

#[test]
fn terminal_failure_clears_presses_and_ignores_late_reply() {
    let mut cycle = active_state();
    let mut processor = processor(OperatingMode::Focus);
    cycle
        .interpretar(&mut processor, input_event(0xff63, 110, false))
        .unwrap();
    cycle.renewed(Instant::now()).unwrap();
    cycle.fail_operation(&mut processor);
    cycle.confirm(confirmation(true));
    assert_eq!(cycle.current_status, StateLearning::Failure);
    assert!(cycle.presses.in_idle());
    assert_eq!(processor.current_items(), 0);
    assert_eq!(cycle.renew, None);
    assert!(cycle.enter().is_err());
    assert!(cycle.request_output().is_err());
}

// A key whose release never came does not keep the keyboard after Escape.
#[test]
fn a_lost_release_does_not_hold_the_capture_after_escape() {
    let mut cycle = active_state();
    let mut processor = processor(OperatingMode::Focus);
    for event in [
        input_event(0xff63, 118, false),
        input_event(0xff1b, 9, false),
        input_event(0xff1b, 9, true),
    ] {
        cycle.interpretar(&mut processor, event).unwrap();
    }
    assert_eq!(cycle.current_status, StateLearning::Exiting);
    let start = Instant::now();
    assert!(!cycle.forget_lost_releases(start) && !cycle.must_release());
    let soon = start + Duration::from_secs(4);
    assert!(!cycle.forget_lost_releases(soon) && !cycle.must_release());
    assert!(cycle.forget_lost_releases(start + Duration::from_secs(5)));
    assert!(cycle.must_release());
}
