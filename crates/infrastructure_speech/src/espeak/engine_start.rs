//! Preparation of the voice transport and the native engine on their owning thread.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use concurrency::{Consumer, Producer, create_ring};
use ffi_espeak::PreparationEspeak;
use ffi_rhvoice::{EngineRhvoice, RequestRhvoice};

use super::worker::{EngineNative, OutputsWorker, labor};
use super::{
    ConfigurationEspeak, Cutoff, ErrorEngineSpeech, Espeak, FailureOrder, MessageText, Order,
    Shared, hours,
};

/// Longest load of a voice. A slow computer reads its files while the whole desktop starts, and a
/// voice that is given up then is missed for the whole session.
const LONGEST_START: Duration = Duration::from_secs(30);

pub(crate) fn create_worker_rhvoice(
    request: RequestRhvoice,
    config: ConfigurationEspeak,
) -> Result<Espeak, ErrorEngineSpeech> {
    make(config, move || {
        EngineRhvoice::make(&request)
            .map(EngineNative::Rhvoice)
            .map_err(ErrorEngineSpeech::Rhvoice)
    })
}

impl Espeak {
    /// The preparation must already have claimed the process's single cycle.
    ///
    /// # Errors
    /// Returns invalid configuration, failed reservation or thread failure.
    pub fn make(
        preparation: PreparationEspeak,
        config: ConfigurationEspeak,
    ) -> Result<Self, ErrorEngineSpeech> {
        make(config, move || {
            Ok(EngineNative::Espeak(preparation.adopt()))
        })
    }
}

struct OutputThread {
    orders: Consumer<Order>,
    pcm: Producer<MessageText>,
    failures: Producer<FailureOrder>,
}

struct Transport {
    orders: Producer<Order>,
    pcm: Consumer<MessageText>,
    failures: Consumer<FailureOrder>,
}

impl Transport {
    fn make(
        config: ConfigurationEspeak,
        buffer_capacity: usize,
    ) -> Result<(Self, OutputThread), ErrorEngineSpeech> {
        let capacity_failures = buffer_capacity
            .checked_mul(2)
            .ok_or(ErrorEngineSpeech::Configuration)?;
        let (orders, receive) = create_ring(config.orders).map_err(ErrorEngineSpeech::Ring)?;
        let (transmit_message, pcm) =
            create_ring(config.blocks_pcm).map_err(ErrorEngineSpeech::Ring)?;
        let (send_failures, failures) =
            create_ring(capacity_failures).map_err(ErrorEngineSpeech::Ring)?;
        Ok((
            Self {
                orders,
                pcm,
                failures,
            },
            OutputThread {
                orders: receive,
                pcm: transmit_message,
                failures: send_failures,
            },
        ))
    }

    fn client(
        self,
        config: ConfigurationEspeak,
        shared_value: Arc<Shared>,
        threadlet: JoinHandle<()>,
        frequency: u32,
    ) -> Espeak {
        let wake = threadlet.thread().clone();
        Espeak {
            orders: self.orders,
            pcm: self.pcm,
            failures: self.failures,
            failure_next: None,
            shared_value,
            threadlet: Some(threadlet),
            wake,
            frequency,
            last_entry: 0,
            last_request_setting: 0,
            last_end: 0,
            last_discard_notified: 0,
            last_epoch: None,
            tracking: hours::Tracking::default(),
            start_epoch: 0,
            audit: 0,
            cutoff: Cutoff::default(),
            partial: None,
            item_position: 0,
            budget: config.readings_per_call,
            error_pending: None,
            last_id_phonemes: 0,
            phoneme_pending: None,
        }
    }
}

fn make(
    config: ConfigurationEspeak,
    mount: impl FnOnce() -> Result<EngineNative, ErrorEngineSpeech> + Send + 'static,
) -> Result<Espeak, ErrorEngineSpeech> {
    let config = config.validate_value()?;
    let buffer_capacity = config
        .orders
        .checked_add(config.blocks_pcm)
        .and_then(|quantity| quantity.checked_add(2))
        .ok_or(ErrorEngineSpeech::Configuration)?;
    let (transport, output_result) = Transport::make(config, buffer_capacity)?;
    let shared_value = Arc::new(Shared::capacity_limited(buffer_capacity)?);
    let current_status = Arc::clone(&shared_value);
    let (ready_state, startup_layer) = mpsc::sync_channel(1);
    let threadlet = thread::Builder::new()
        .name("hilo_voz".into())
        .spawn(move || start_thread(config, output_result, &current_status, &ready_state, mount))
        .map_err(ErrorEngineSpeech::Strand)?;
    let frequency = match startup_layer.recv_timeout(LONGEST_START) {
        Ok(outcome) => outcome?,
        Err(error) => {
            shared_value.close_out.store(true, Ordering::Release);
            threadlet.thread().unpark();
            // The worker may be stopped inside C and keeps its resources.
            return Err(ErrorEngineSpeech::Startup(error));
        }
    };
    Ok(transport.client(config, shared_value, threadlet, frequency))
}

fn start_thread(
    config: ConfigurationEspeak,
    output_result: OutputThread,
    current_status: &Shared,
    ready_state: &mpsc::SyncSender<Result<u32, ErrorEngineSpeech>>,
    mount: impl FnOnce() -> Result<EngineNative, ErrorEngineSpeech>,
) {
    let engine = match mount() {
        Ok(engine) => engine,
        Err(error) => {
            let _ = ready_state.send(Err(error));
            return;
        }
    };
    let frequency = engine.frequency();
    if current_status.close_out.load(Ordering::Acquire) || ready_state.send(Ok(frequency)).is_err()
    {
        return;
    }
    let outputs = OutputsWorker::new_instance(
        output_result.pcm,
        output_result.failures,
        config,
        frequency,
        &engine,
    );
    labor(
        engine,
        output_result.orders,
        outputs,
        current_status,
        config.timeout_without_consumer,
    );
}

#[cfg(test)]
mod test_suite {
    use super::*;

    // Right after the computer starts, a voice may take many seconds to give its answer.
    #[test]
    fn a_slow_voice_is_waited_for() {
        let outcome = make(ConfigurationEspeak::default(), || {
            thread::sleep(Duration::from_secs(6));
            Err(ErrorEngineSpeech::Configuration)
        });
        assert!(matches!(outcome, Err(ErrorEngineSpeech::Configuration)));
    }
}
