//! Tests the production path and output with a substituted emitter.
#![cfg(test)]
#![allow(clippy::unwrap_used)]

use concurrency::{Consumer, Producer, Reading, create_ring};
use domain::{AlphabetPhonetic, NamePhonetic};

use super::*;
use crate::espeak::{MessageText, SIZE_BLOCK};

fn scenario(spoken_text: &str, operation_mode: SpellingMode) -> (OrderText, Shared) {
    let shared_value = Shared::capacity_limited(32).unwrap();
    let order = OrderText::new_instance(
        17,
        spoken_text,
        shared_value.epoch.current_item(),
        ModeSynthesis::Spelling(operation_mode),
    )
    .unwrap();
    (order, shared_value)
}

fn channels() -> (Producer<MessageText>, Consumer<MessageText>) {
    create_ring(16).unwrap()
}

fn check_end(pcm: &mut Consumer<MessageText>, order: &OrderText) {
    let Reading::Element(MessageText::End(id, epoch)) = pcm.receive() else {
        panic!("falta fin unico");
    };
    assert_eq!(id, order.id);
    assert_eq!(epoch, order.epoch);
    assert!(matches!(pcm.receive(), Reading::Blank));
}

#[test]
fn preserves_scalars_and_partials_between_chars_with_single_end() {
    let (order, shared_value) = scenario("aÑ\u{301}", SpellingMode::Ordinary);
    let (mut transmit_message, mut receive) = channels();
    let output_result = OutputSynthesis::new_instance(
        &order,
        &mut transmit_message,
        &shared_value,
        std::time::Duration::from_secs(1),
        None,
    );
    let mut names = Vec::new();
    let outcome = execute_synthesis(
        order.spoken_text.cstr().unwrap(),
        &order,
        output_result,
        |value_type, spoken_text, output_result| {
            assert_eq!(value_type, TypeFragment::Key);
            names.push(spoken_text.to_str().unwrap().to_owned());
            assert!(output_result.receive(&[16384; 100]));
            Ok(ResultSynthesis::Finished)
        },
    )
    .unwrap();
    assert_eq!(outcome, ResultSynthesis::Finished);
    assert_eq!(names, ["a", "Ñ", "\u{301}"]);
    for sequence_length in [SIZE_BLOCK, 44] {
        let Reading::Element(MessageText::Pcm(block_segment)) = receive.receive() else {
            panic!("falta bloque");
        };
        assert_eq!(
            (block_segment.id, block_segment.epoch),
            (order.id, order.epoch)
        );
        assert_eq!(block_segment.sequence_length, sequence_length);
        assert!(
            block_segment.samples[..sequence_length]
                .iter()
                .all(|demonstration| demonstration.to_bits() == 0.5_f32.to_bits())
        );
    }
    check_end(&mut receive, &order);
}

#[test]
fn phonetic_mode_emits_words_and_original_fallback_unchanged() {
    static NAMES: [NamePhonetic; 1] = [NamePhonetic {
        letter: 'a',
        object_name: "alfa",
    }];
    let operation_mode = SpellingMode::Phonetic(AlphabetPhonetic::new_item(&NAMES).unwrap());
    let (order, shared_value) = scenario("AaÁ!", operation_mode);
    let (mut transmit_message, mut receive) = channels();
    let output_result = OutputSynthesis::new_instance(
        &order,
        &mut transmit_message,
        &shared_value,
        std::time::Duration::from_secs(1),
        None,
    );
    let mut fragments = Vec::new();
    execute_synthesis(
        order.spoken_text.cstr().unwrap(),
        &order,
        output_result,
        |value_type, spoken_text, _output| {
            fragments.push((value_type, spoken_text.to_str().unwrap().to_owned()));
            Ok(ResultSynthesis::Finished)
        },
    )
    .unwrap();
    assert_eq!(
        fragments,
        [
            (TypeFragment::TextContent, "alfa".into()),
            (TypeFragment::TextContent, "alfa".into()),
            (TypeFragment::Key, "Á".into()),
            (TypeFragment::Key, "!".into()),
        ]
    );
    check_end(&mut receive, &order);
}

#[test]
fn cutoff_between_characters_emits_no_suffix_or_end() {
    let (order, shared_value) = scenario("abc", SpellingMode::Ordinary);
    let (mut transmit_message, mut receive) = channels();
    let output_result = OutputSynthesis::new_instance(
        &order,
        &mut transmit_message,
        &shared_value,
        std::time::Duration::from_secs(1),
        None,
    );
    let mut calls = 0;
    let outcome = execute_synthesis(
        order.spoken_text.cstr().unwrap(),
        &order,
        output_result,
        |_type, _text, output_result| {
            calls += 1;
            assert!(output_result.receive(&[20; 10]));
            assert!(shared_value.epoch.move_ahead().is_some());
            Ok(ResultSynthesis::Finished)
        },
    )
    .unwrap();
    assert_eq!(outcome, ResultSynthesis::CancelledItem);
    assert_eq!(calls, 1);
    assert!(matches!(receive.receive(), Reading::Blank));
}

#[test]
fn intermediate_failure_preserves_error_and_does_not_publish_end() {
    let (order, shared_value) = scenario("abc", SpellingMode::Ordinary);
    let (mut transmit_message, mut receive) = channels();
    let output_result = OutputSynthesis::new_instance(
        &order,
        &mut transmit_message,
        &shared_value,
        std::time::Duration::from_secs(1),
        None,
    );
    let mut calls = 0;
    let outcome = execute_synthesis(
        order.spoken_text.cstr().unwrap(),
        &order,
        output_result,
        |_type, _text, output_result| {
            calls += 1;
            if calls == 2 {
                return Err(ErrorEspeak::NameKeyInvalid);
            }
            assert!(output_result.receive(&[20; SIZE_BLOCK]));
            Ok(ResultSynthesis::Finished)
        },
    );
    assert!(matches!(outcome, Err(ErrorEspeak::NameKeyInvalid)));
    assert_eq!(calls, 2);
    assert!(matches!(
        receive.receive(),
        Reading::Element(MessageText::Pcm(_))
    ));
    assert!(matches!(receive.receive(), Reading::Blank));
}

#[test]
fn stopped_receiver_does_not_process_more_characters() {
    let (order, shared_value) = scenario("abc", SpellingMode::Ordinary);
    let (mut transmit_message, mut receive) = channels();
    let output_result = OutputSynthesis::new_instance(
        &order,
        &mut transmit_message,
        &shared_value,
        std::time::Duration::from_secs(1),
        None,
    );
    let mut calls = 0;
    let outcome = execute_synthesis(
        order.spoken_text.cstr().unwrap(),
        &order,
        output_result,
        |_type, _text, _output| {
            calls += 1;
            Ok(ResultSynthesis::StoppedPerReceiver)
        },
    )
    .unwrap();
    assert_eq!(outcome, ResultSynthesis::StoppedPerReceiver);
    assert_eq!(calls, 1);
    assert!(matches!(receive.receive(), Reading::Blank));
}

#[test]
fn empty_input_publishes_only_end_and_final_cutoff_suppresses_it() {
    let (order, shared_value) = scenario("", SpellingMode::Ordinary);
    let (mut transmit_message, mut receive) = channels();
    let output_result = OutputSynthesis::new_instance(
        &order,
        &mut transmit_message,
        &shared_value,
        std::time::Duration::from_secs(1),
        None,
    );
    execute_synthesis(
        order.spoken_text.cstr().unwrap(),
        &order,
        output_result,
        |_, _, _| panic!("vacio no sintetiza"),
    )
    .unwrap();
    check_end(&mut receive, &order);
    let (order, shared_value) = scenario("a", SpellingMode::Ordinary);
    let output_result = OutputSynthesis::new_instance(
        &order,
        &mut transmit_message,
        &shared_value,
        std::time::Duration::from_secs(1),
        None,
    );
    execute_synthesis(
        order.spoken_text.cstr().unwrap(),
        &order,
        output_result,
        |_, _, _| {
            assert!(shared_value.epoch.move_ahead().is_some());
            Ok(ResultSynthesis::Finished)
        },
    )
    .unwrap();
    assert!(matches!(receive.receive(), Reading::Blank));
}
