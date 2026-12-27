//! Cut as the first treatment of the event, before virtuals or commands.

use application_layer::{CutSpeech, CutoffImmediate, ErrorCutoff};
use domain::{OperatingMode, PolicyCutoffKeyboard};

use crate::keyboard::EventKeyboard;

/// Keeps the original event even when one of the targets fails.
#[derive(Debug, PartialEq, Eq)]
pub struct EventWithCutoff<V, A> {
    pub input_event: EventKeyboard,
    /// Capture mode confirmed when the event is delivered.
    pub captured_mode: OperatingMode,
    /// `none` means the policy did not request a cut.
    pub result_cutoff: Option<Result<(), ErrorCutoff<V, A>>>,
    /// The speech in progress answers this key, so the key did not cut it.
    pub answered: bool,
}

/// Modifiers of the compositor's map: shift, control, caps, meta, alt, super, hyper and `AltGr`.
pub(crate) const fn is_modifier(symbol: u32) -> bool {
    matches!(symbol, 0xFFE1..=0xFFEE | 0xFE03)
}

/// Cuts before returning the event for later interpretation. The control and modifier symbols come
/// from the compositor's map, not from its xkb mask. Each repeat received as a press represents
/// another cut.
pub fn cut_per_event<V: CutoffImmediate, A: CutoffImmediate>(
    input_event: EventKeyboard,
    policy: PolicyCutoffKeyboard,
    voice: &V,
    audio: &A,
) -> EventWithCutoff<V::Error, A::Error> {
    let control_check = input_event.control_check();
    let modifier = is_modifier(input_event.symbol);
    let must_cut = policy.must_cut_event(input_event.pressed_key(), control_check, modifier);
    // An application never answers a modifier alone, so Control always silences.
    let answered = must_cut && !modifier && audio.keep_answer();
    let result_cutoff = (must_cut && !answered).then(|| CutSpeech::with_controls(voice, audio));
    EventWithCutoff {
        input_event,
        captured_mode: OperatingMode::Focus,
        result_cutoff,
        answered,
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;
    use std::cell::Cell;

    struct Control<'a> {
        trace: &'a Cell<u8>,
        step: u8,
        fail_operation: bool,
    }

    impl CutoffImmediate for Control<'_> {
        type Error = u8;
        fn cut_off(&self) -> Result<(), Self::Error> {
            self.trace.set(self.trace.get() * 10 + self.step);
            if self.fail_operation {
                Err(self.step)
            } else {
                Ok(())
            }
        }
    }

    fn input_event(symbol: u32, released_resource: bool) -> EventKeyboard {
        EventKeyboard {
            released_resource,
            symbol,
            current_status: 0xDEAD,
            unichar: 0,
            source_code: 42,
        }
    }

    #[test]
    fn both_controls_and_errors_are_checked_before_event_delivery() {
        for fail_speech in [false, true] {
            for fail_audio in [false, true] {
                let trace = Cell::new(0);
                let voice = Control {
                    trace: &trace,
                    step: 2,
                    fail_operation: fail_speech,
                };
                let audio = Control {
                    trace: &trace,
                    step: 1,
                    fail_operation: fail_audio,
                };
                let original = input_event(97, false);
                let delivered_value =
                    cut_per_event(original, PolicyCutoffKeyboard::AnyKeystroke, &voice, &audio);
                assert_eq!(trace.get(), 12);
                assert_eq!(delivered_value.input_event, original);
                let anticipated = if fail_speech || fail_audio {
                    Err(ErrorCutoff {
                        voice: fail_speech.then_some(2),
                        audio: fail_audio.then_some(1),
                    })
                } else {
                    Ok(())
                };
                assert_eq!(delivered_value.result_cutoff, Some(anticipated));
            }
        }
    }

    #[test]
    fn control_alone_recognizes_both_symbols_and_never_cuts_releases() {
        for policy in [
            PolicyCutoffKeyboard::AnyKeystroke,
            PolicyCutoffKeyboard::OnlyControl,
            PolicyCutoffKeyboard::AnyKeystrokeExceptModifiers,
        ] {
            for symbol in [0xFFE3, 0xFFE4, 97, 0] {
                for released_resource in [false, true] {
                    let trace = Cell::new(0);
                    let voice = Control {
                        trace: &trace,
                        step: 2,
                        fail_operation: false,
                    };
                    let audio = Control {
                        trace: &trace,
                        step: 1,
                        fail_operation: false,
                    };
                    let original = input_event(symbol, released_resource);
                    let delivered_value = cut_per_event(original, policy, &voice, &audio);
                    let modifier = (0xFFE1..=0xFFEE).contains(&symbol);
                    let anticipated = !released_resource
                        && match policy {
                            PolicyCutoffKeyboard::AnyKeystroke => true,
                            PolicyCutoffKeyboard::OnlyControl => matches!(symbol, 0xFFE3 | 0xFFE4),
                            PolicyCutoffKeyboard::AnyKeystrokeExceptModifiers => {
                                !modifier || matches!(symbol, 0xFFE3 | 0xFFE4)
                            }
                        };
                    assert_eq!(trace.get(), if anticipated { 12 } else { 0 });
                    assert_eq!(delivered_value.input_event, original);
                    assert_eq!(delivered_value.result_cutoff, anticipated.then_some(Ok(())));
                }
            }
        }
    }

    // Speech that has just begun, with a count of the keys that asked about it.
    struct Answer<'a> {
        control: Control<'a>,
        asked: Cell<u8>,
    }

    impl CutoffImmediate for Answer<'_> {
        type Error = u8;
        fn cut_off(&self) -> Result<(), Self::Error> {
            self.control.cut_off()
        }
        fn keep_answer(&self) -> bool {
            self.asked.set(self.asked.get() + 1);
            true
        }
    }

    #[test]
    fn late_key_keeps_its_answer_but_control_always_silences() {
        const LETTER: u32 = 97;
        const CONTROL: u32 = 0xFFE3;
        let any = PolicyCutoffKeyboard::AnyKeystrokeExceptModifiers;
        for (symbol, released, policy, answered, cut) in [
            (LETTER, false, any, true, false),
            (LETTER, true, any, false, false),
            (CONTROL, false, any, false, true),
            (
                LETTER,
                false,
                PolicyCutoffKeyboard::OnlyControl,
                false,
                false,
            ),
        ] {
            let trace = Cell::new(0);
            let control = |step| Control {
                trace: &trace,
                step,
                fail_operation: false,
            };
            let audio = Answer {
                control: control(1),
                asked: Cell::new(0),
            };
            let event = cut_per_event(input_event(symbol, released), policy, &control(2), &audio);
            assert_eq!(event.answered, answered);
            assert_eq!(event.result_cutoff, cut.then_some(Ok(())));
            assert_eq!(trace.get(), if cut { 12 } else { 0 });
            assert_eq!(audio.asked.get(), u8::from(answered));
        }
    }
}
