//! Runs text, keys and the full spelling run under the same order.

use std::ffi::CStr;
use std::sync::atomic::Ordering;

use concurrency::Producer;
use domain::{MAX_NAME_PHONETIC_BYTES, SpellingMode};
use ffi_espeak::{EngineEspeak, ErrorEspeak, ResultSynthesis};

use super::cache::{CacheEspeak, Capture};
use super::output_synthesis::OutputSynthesis;
use super::{
    FAILURE_PROTOCOL, FailureOrder, ModeSynthesis, OrderText, SIZE_BLOCK, Shared, publish_failure,
    recover_failure,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TypeFragment {
    TextContent,
    Key,
}

pub(super) fn synthesize_order(
    engine: &mut EngineEspeak,
    order: &OrderText,
    output_result: OutputSynthesis<'_>,
    failures: &mut Producer<FailureOrder>,
    cache: &mut Option<CacheEspeak>,
) {
    let shared_value = output_result.shared_value();
    let Ok(spoken_text) = order.spoken_text.cstr() else {
        shared_value
            .current_status
            .store(FAILURE_PROTOCOL, Ordering::Release);
        return;
    };
    let outcome = match cache {
        Some(cache) => synthesize_with_cache(engine, order, spoken_text, output_result, cache),
        None => synthesize_in_engine(engine, order, spoken_text, output_result, None),
    };
    if let Err(error) = outcome {
        if let Some(cache) = cache {
            cache.invalidate();
        }
        register_failure(engine, order, failures, shared_value, error);
    }
}

pub(super) fn synthesize_rhvoice(
    engine: &mut ffi_rhvoice::EngineRhvoice,
    order: &OrderText,
    mut output_result: OutputSynthesis<'_>,
    failures: &mut Producer<FailureOrder>,
) {
    let shared_value = output_result.shared_value();
    let Ok(spoken_text) = order.spoken_text.cstr() else {
        shared_value
            .current_status
            .store(FAILURE_PROTOCOL, Ordering::Release);
        return;
    };
    let spell = !matches!(order.operation_mode, ModeSynthesis::TextContent);
    match engine.synthesize(spoken_text, spell, |pcm| output_result.receive(pcm)) {
        Ok(true) => {
            let _ = output_result.finalize();
        }
        Ok(false) => {}
        Err(source_object) => {
            shared_value
                .discard_notice(order.id)
                .store(order.id, Ordering::Release);
            publish_failure(
                failures,
                FailureOrder::Rhvoice {
                    id: order.id,
                    source_object,
                },
                shared_value,
            );
        }
    }
}

fn synthesize_with_cache(
    engine: &mut EngineEspeak,
    order: &OrderText,
    spoken_text: &CStr,
    mut output_result: OutputSynthesis<'_>,
    cache: &mut CacheEspeak,
) -> Result<ResultSynthesis, ErrorEspeak> {
    if let Some(pcm) = cache.look_up(order) {
        output_result
            .shared_value()
            .metrics
            .hits_cache
            .fetch_add(1, Ordering::Relaxed);
        for block_segment in pcm.chunks(SIZE_BLOCK) {
            if !output_result.receive(block_segment) {
                return Ok(ResultSynthesis::CancelledItem);
            }
        }
        return Ok(finalize(output_result));
    }
    let outcome = synthesize_in_engine(
        engine,
        order,
        spoken_text,
        output_result,
        cache.begin_operation(order),
    );
    if matches!(outcome, Ok(ResultSynthesis::Finished)) {
        cache.store_value(order);
    }
    outcome
}

fn synthesize_in_engine(
    engine: &mut EngineEspeak,
    order: &OrderText,
    spoken_text: &CStr,
    output_result: OutputSynthesis<'_>,
    mut capture: Option<&mut Capture>,
) -> Result<ResultSynthesis, ErrorEspeak> {
    let shared_value = output_result.shared_value();
    execute_synthesis(
        spoken_text,
        order,
        output_result,
        |value_type, spoken_text, output_result| {
            let receive = |samples: &[i16]| {
                if let Some(capture) = capture.as_deref_mut() {
                    capture.add_to_end(samples);
                }
                output_result.receive(samples)
            };
            match value_type {
                TypeFragment::TextContent => {
                    engine.synthesize(spoken_text, receive, &shared_value.close_out)
                }
                TypeFragment::Key => {
                    engine.synthesize_key(spoken_text, receive, &shared_value.close_out)
                }
            }
        },
    )
}

fn execute_synthesis<'a>(
    spoken_text: &CStr,
    order: &OrderText,
    mut output_result: OutputSynthesis<'a>,
    mut emit: impl FnMut(
        TypeFragment,
        &CStr,
        &mut OutputSynthesis<'a>,
    ) -> Result<ResultSynthesis, ErrorEspeak>,
) -> Result<ResultSynthesis, ErrorEspeak> {
    let shared_value = output_result.shared_value();
    let outcome = traverse_synthesis(
        spoken_text,
        order.operation_mode,
        || shared_value.current_state(order.epoch) && !shared_value.cancelled_request(order.id),
        |value_type, spoken_text| emit(value_type, spoken_text, &mut output_result),
    )?;
    if matches!(outcome, ResultSynthesis::Finished) {
        return Ok(finalize(output_result));
    }
    Ok(outcome)
}

fn finalize(output_result: OutputSynthesis<'_>) -> ResultSynthesis {
    if output_result.finalize() {
        ResultSynthesis::Finished
    } else {
        ResultSynthesis::CancelledItem
    }
}

fn traverse_synthesis(
    spoken_text: &CStr,
    operation_mode: ModeSynthesis,
    keep_going: impl FnMut() -> bool,
    mut emit: impl FnMut(TypeFragment, &CStr) -> Result<ResultSynthesis, ErrorEspeak>,
) -> Result<ResultSynthesis, ErrorEspeak> {
    match operation_mode {
        ModeSynthesis::TextContent => emit(TypeFragment::TextContent, spoken_text),
        ModeSynthesis::Key => emit(TypeFragment::Key, spoken_text),
        ModeSynthesis::Spelling(operation_mode) => {
            let spoken_text = spoken_text
                .to_str()
                .map_err(|_| ErrorEspeak::NameKeyInvalid)?;
            traverse_spelling(spoken_text, operation_mode, keep_going, emit)
        }
    }
}

fn traverse_spelling(
    spoken_text: &str,
    operation_mode: SpellingMode,
    mut keep_going: impl FnMut() -> bool,
    mut emit: impl FnMut(TypeFragment, &CStr) -> Result<ResultSynthesis, ErrorEspeak>,
) -> Result<ResultSynthesis, ErrorEspeak> {
    for character in spoken_text.chars() {
        if !keep_going() {
            return Ok(ResultSynthesis::CancelledItem);
        }
        let mut bytes = [0; MAX_NAME_PHONETIC_BYTES + 1];
        let (value_type, sequence_length) = prepare_fragment(character, operation_mode, &mut bytes);
        let object_name = CStr::from_bytes_with_nul(&bytes[..=sequence_length])
            .map_err(|_| ErrorEspeak::NameKeyInvalid)?;
        let outcome = emit(value_type, object_name)?;
        if !matches!(outcome, ResultSynthesis::Finished) {
            return Ok(outcome);
        }
    }
    Ok(ResultSynthesis::Finished)
}

fn prepare_fragment(
    character: char,
    operation_mode: SpellingMode,
    bytes: &mut [u8; MAX_NAME_PHONETIC_BYTES + 1],
) -> (TypeFragment, usize) {
    if let SpellingMode::Phonetic(alphabet) = operation_mode
        && let Some(object_name) = alphabet.object_name(character)
    {
        bytes[..object_name.len()].copy_from_slice(object_name.as_bytes());
        return (TypeFragment::TextContent, object_name.len());
    }
    let sequence_length = character.encode_utf8(bytes).len();
    (TypeFragment::Key, sequence_length)
}

fn register_failure(
    engine: &mut EngineEspeak,
    order: &OrderText,
    failures: &mut Producer<FailureOrder>,
    shared_value: &Shared,
    error: ErrorEspeak,
) {
    shared_value
        .discard_notice(order.id)
        .store(order.id, Ordering::Release);
    match recover_failure(engine, error) {
        Ok(source_object) => publish_failure(
            failures,
            FailureOrder::Announcement {
                id: order.id,
                source_object,
            },
            shared_value,
        ),
        Err(error) => {
            shared_value.terminal_id.store(order.id, Ordering::Release);
            shared_value.fail_operation(error);
        }
    }
}

#[cfg(test)]
#[path = "tests_synthesis.rs"]
mod test_suite;
