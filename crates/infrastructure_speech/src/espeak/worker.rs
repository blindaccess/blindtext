//! Dispatches one order at a time and keeps the worker's publication sequence.

mod word_cache;

use std::io::Write as _;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::Duration;
use word_cache::WordCache;

use concurrency::{Consumer, Producer, Reading};
use ffi_espeak::{EngineEspeak, ErrorEspeak, SettingEspeak};
use ffi_rhvoice::EngineRhvoice;

use crate::espeak::dump_data::Dump;
use crate::espeak::hours::Milestone;
use crate::phonemes::{ModePhonemes, RequestPhonemes, process_and_notify};
use crate::trim_final::TrimSilenceFinal;
use crate::trim_silence::TrimSilenceInitial;

use super::cache::CacheEspeak;
use super::output_synthesis::OutputSynthesis;
use super::synthesis::{synthesize_order, synthesize_rhvoice};
use super::{
    CLOSED, ConfigurationEspeak, FailureOrder, LIVE, MessageText, Order, OrderText, SETTING_FAILED,
    Shared, apply_setting, publish_failure, recover_failure,
};

/// Output rings the worker owns for its whole cycle, and the silence-trimming policies of each
/// synthesis.
pub(super) struct OutputsWorker {
    pcm: Producer<MessageText>,
    failures: Producer<FailureOrder>,
    trim_silence_initial: bool,
    trim_final: TrimSilenceFinal,
    cache: Option<CacheEspeak>,
    word_cache: WordCache,
    /// Diagnostic dump of the published PCM; off unless `BLINDTEXT_VOLCAR_VOZ` is set.
    dump_data: Option<Dump>,
}

impl OutputsWorker {
    pub(super) fn new(
        pcm: Producer<MessageText>,
        failures: Producer<FailureOrder>,
        config: ConfigurationEspeak,
        frequency: u32,
        engine: &EngineNative,
    ) -> Self {
        Self {
            pcm,
            failures,
            trim_silence_initial: config.trim_silence_initial,
            trim_final: trim_final_of(config, frequency),
            cache: if matches!(engine, EngineNative::Espeak(_)) {
                CacheEspeak::new()
            } else {
                None
            },
            word_cache: WordCache::new(),
            dump_data: Dump::from_environment(),
        }
    }
}

/// The trailing-silence trimming of each order, with the minimum pause converted to voice samples.
fn trim_final_of(config: ConfigurationEspeak, frequency: u32) -> TrimSilenceFinal {
    TrimSilenceFinal::according_to(
        config.trim_silence_final,
        pause_to_samples(config.pause_final, frequency),
    )
    .with_maximum_interior(
        config
            .pause_maximum
            .map(|maximum_limit| pause_to_samples(maximum_limit, frequency)),
    )
}

/// The pause in samples at the voice's frequency, rounded down.
fn pause_to_samples(pause: Duration, frequency: u32) -> usize {
    let micros = u64::try_from(pause.as_micros()).unwrap_or(u64::MAX);
    let samples = micros.saturating_mul(u64::from(frequency)) / 1_000_000;
    usize::try_from(samples).unwrap_or(usize::MAX)
}

pub(super) enum StepWork {
    Proceed,
    Finish,
    Exit,
}

pub(super) enum EngineNative {
    Espeak(EngineEspeak),
    Rhvoice(EngineRhvoice),
}

impl EngineNative {
    pub(super) fn frequency(&self) -> u32 {
        match self {
            Self::Espeak(engine) => engine.frequency(),
            Self::Rhvoice(engine) => engine.frequency(),
        }
    }
}

pub(super) fn labor(
    mut engine: EngineNative,
    mut orders: Consumer<Order>,
    mut outputs: OutputsWorker,
    shared_value: &Shared,
    deadline: Duration,
) {
    while !shared_value.close_out.load(Ordering::Acquire)
        && !shared_value.exhausted.load(Ordering::Acquire)
    {
        let order = match orders.receive() {
            Reading::Element(order) => order,
            Reading::Blank => {
                thread::park();
                continue;
            }
            Reading::Disconnected => break,
        };
        match process_order(&mut engine, &order, &mut outputs, shared_value, deadline) {
            StepWork::Proceed => {}
            StepWork::Finish => break,
            StepWork::Exit => return,
        }
    }
    let _ = shared_value.current_status.compare_exchange(
        LIVE,
        CLOSED,
        Ordering::Release,
        Ordering::Relaxed,
    );
    if let Some(dump_data) = outputs.dump_data.take()
        && let Err(error) = dump_data.shut()
    {
        let _ = writeln!(std::io::stderr(), "espeak.volcado: {error}");
    }
}

fn process_order(
    engine: &mut EngineNative,
    order: &Order,
    outputs: &mut OutputsWorker,
    shared_value: &Shared,
    deadline: Duration,
) -> StepWork {
    match order {
        Order::TextContent(order) => process_text(engine, order, outputs, shared_value, deadline),
        _ => match engine {
            EngineNative::Espeak(engine) => {
                process_control_espeak(engine, order, outputs, shared_value)
            }
            EngineNative::Rhvoice(_) => StepWork::Finish,
        },
    }
}

fn process_control_espeak(
    engine: &mut EngineEspeak,
    order: &Order,
    outputs: &mut OutputsWorker,
    shared_value: &Shared,
) -> StepWork {
    match order {
        Order::TextContent(_) => StepWork::Finish,
        Order::Phonemes(submission) => {
            process_phonemes(engine, submission, shared_value, &mut outputs.word_cache);
            StepWork::Proceed
        }
        // The adjustments carry no epoch: a text cut cannot discard them.
        Order::Setting {
            submission,
            setting,
        } => {
            outputs.word_cache.invalidate();
            if let Some(cache) = &mut outputs.cache {
                cache.invalidate();
            }
            process_setting(
                engine,
                (EngineEspeak::apply_setting, recover_failure),
                (*submission, *setting),
                &mut outputs.failures,
                shared_value,
            )
        }
    }
}

fn process_text(
    engine: &mut EngineNative,
    order: &OrderText,
    outputs: &mut OutputsWorker,
    shared_value: &Shared,
    deadline: Duration,
) -> StepWork {
    shared_value.note_time(order.id, Milestone::Taken);
    if !wait_acceptance(order.id, shared_value) {
        return StepWork::Exit;
    }
    if !shared_value.current_state(order.epoch) || shared_value.cancelled_request(order.id) {
        mark_processed(shared_value, order.id);
        return StepWork::Proceed;
    }
    let clipping = TrimSilenceInitial::according_to(outputs.trim_silence_initial);
    let output_result = OutputSynthesis::new(
        order,
        &mut outputs.pcm,
        shared_value,
        deadline,
        outputs.dump_data.as_mut(),
    )
    .with_trim(clipping)
    .with_trim_final(outputs.trim_final);
    match engine {
        EngineNative::Espeak(engine) => synthesize_order(
            engine,
            order,
            output_result,
            &mut outputs.failures,
            &mut outputs.cache,
        ),
        EngineNative::Rhvoice(engine) => {
            synthesize_rhvoice(engine, order, output_result, &mut outputs.failures);
        }
    }
    shared_value.note_time(order.id, Milestone::End);
    mark_processed(shared_value, order.id);
    state_of_step(shared_value)
}

/// Records that the order has nothing more to publish and notifies the consumer: without this
/// notice, whoever sleeps waiting for PCM would not learn that the phrase has ended.
fn mark_processed(shared_value: &Shared, id: u64) {
    shared_value.processed.store(id, Ordering::Release);
    shared_value.consumer.wake();
}

fn wait_acceptance(id: u64, shared_value: &Shared) -> bool {
    while shared_value.accepted.load(Ordering::Acquire) < id {
        if shared_value.close_out.load(Ordering::Acquire)
            || shared_value.exhausted.load(Ordering::Acquire)
        {
            return false;
        }
        thread::park();
    }
    true
}

/// How an engine takes a setting, and how it comes back from a failure.
pub(super) type WaysOfSetting<E> = (
    fn(&mut E, SettingEspeak) -> Result<(), ErrorEspeak>,
    fn(&mut E, ErrorEspeak) -> Result<ErrorEspeak, ErrorEspeak>,
);

// Apply a setting once its request is there, and tell what became of it.
pub(super) fn process_setting<E>(
    engine: &mut E,
    (apply, recover): WaysOfSetting<E>,
    (submission, setting): (u64, SettingEspeak),
    failures: &mut Producer<FailureOrder>,
    shared_value: &Shared,
) -> StepWork {
    while shared_value.setting(submission).id.load(Ordering::Acquire) != submission {
        if shared_value.close_out.load(Ordering::Acquire) {
            return StepWork::Exit;
        }
        thread::park();
    }
    let applied = apply_setting(submission, setting, shared_value, |setting| {
        apply(engine, setting)
    });
    let Err(error) = applied else {
        // whoever waits for the setting may be asleep
        shared_value.consumer.wake();
        return StepWork::Proceed;
    };
    match recover(engine, error) {
        Ok(source_object) => {
            shared_value
                .setting(submission)
                .current_status
                .store(SETTING_FAILED, Ordering::Release);
            let failure = FailureOrder::Setting {
                submission,
                source_object,
            };
            publish_failure(failures, failure, shared_value);
            shared_value.consumer.wake();
        }
        Err(error) => shared_value.fail_operation(error),
    }
    state_of_step(shared_value)
}

fn state_of_step(shared_value: &Shared) -> StepWork {
    if shared_value.current_status.load(Ordering::Acquire) == LIVE {
        StepWork::Proceed
    } else {
        StepWork::Finish
    }
}

fn process_phonemes(
    engine: &mut EngineEspeak,
    submission: &RequestPhonemes,
    shared_value: &Shared,
    word_cache: &mut WordCache,
) {
    process_and_notify(
        submission,
        || {
            shared_value.close_out.load(Ordering::Acquire)
                || shared_value.exhausted.load(Ordering::Acquire)
                || shared_value.current_status.load(Ordering::Acquire) != LIVE
        },
        || shared_value.current_state(submission.epoch),
        |text, destination, keep_going| match submission.operation_mode {
            ModePhonemes::Original => engine.phonemize(text, destination, keep_going),
            ModePhonemes::Daniela => {
                word_cache.phonemize(text, destination, keep_going, |output, active| {
                    super::daniela_ipa::phonemize(engine, text, output, active)
                })
            }
        },
        || shared_value.consumer.wake(),
    );
}

#[cfg(test)]
mod test_suite {
    use std::time::Duration;

    use super::pause_to_samples;

    #[test]
    fn converts_pause_to_samples_at_speech_rate() {
        assert_eq!(pause_to_samples(Duration::from_millis(120), 22_050), 2_646);
        assert_eq!(pause_to_samples(Duration::ZERO, 22_050), 0);
        assert_eq!(pause_to_samples(Duration::from_secs(2), 192_000), 384_000);
    }
}
