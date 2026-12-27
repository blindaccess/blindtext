//! Publication of PCM frames and shared backpressure.

use std::time::Duration;

use super::super::pcm::BlockPcm;
use super::{RETRY, StateThread};
use crate::piper::AcceptancePcmPiper;
use concurrency::{ErrorSending, MarkGeneration};

/// Enqueues complete frames in order, while the order's mark remains valid.
pub(super) fn write_segment(
    samples: &[f32],
    current_status: &mut StateThread<'_>,
    mark: MarkGeneration,
    frequency: u32,
    startup_state: &mut Option<u64>,
) -> AcceptancePcmPiper {
    let (pictures, remaining_excess) = samples.as_chunks();
    if !remaining_excess.is_empty() {
        return AcceptancePcmPiper::Denied;
    }
    for frame_state in pictures {
        let block_segment = BlockPcm {
            samples: *frame_state,
            mark,
            startup_state: *startup_state,
        };
        if !enqueue_block(current_status, &block_segment) {
            return AcceptancePcmPiper::Denied;
        }
        *startup_state = None;
    }
    if !pictures.is_empty() {
        wake_consumer(current_status);
    }
    occupancy(current_status, mark, frequency)
}

pub(super) fn occupancy(
    current_status: &StateThread<'_>,
    mark: MarkGeneration,
    frequency: u32,
) -> AcceptancePcmPiper {
    if !current_status.is_wanted(mark) {
        return AcceptancePcmPiper::Denied;
    }
    AcceptancePcmPiper::Queued {
        audio_pending: pending_audio(current_status, mark, frequency),
    }
}

/// What is left to play of a generation.
pub(super) fn pending_audio(
    current_status: &StateThread<'_>,
    mark: MarkGeneration,
    frequency: u32,
) -> Duration {
    playing_time(current_status.pcm.pending_items(mark), frequency)
}

/// How long some samples last.
pub(super) fn playing_time(samples: u64, frequency: u32) -> Duration {
    Duration::from_nanos(samples * 1_000_000_000 / u64::from(frequency))
}

pub(super) fn wake_consumer(current_status: &StateThread<'_>) {
    if let Some(threadlet) = current_status.consumer.get() {
        threadlet.unpark();
    }
}

pub(super) fn enqueue_block(
    current_status: &mut StateThread<'_>,
    block_segment: &BlockPcm,
) -> bool {
    if !current_status.is_wanted(block_segment.mark) {
        return false;
    }
    match current_status.pcm.transmit_message(block_segment) {
        Ok(()) => return true,
        Err(ErrorSending::ConsumerClosed(())) => return false,
        Err(ErrorSending::Filled(())) => {}
    }
    current_status.pcm.announce_wait(true);
    wake_consumer(current_status);
    let accepted = wait_space(current_status, block_segment);
    current_status.pcm.announce_wait(false);
    accepted
}

fn wait_space(current_status: &mut StateThread<'_>, block_segment: &BlockPcm) -> bool {
    while current_status.is_wanted(block_segment.mark) {
        match current_status.pcm.transmit_message(block_segment) {
            Ok(()) => return true,
            Err(ErrorSending::Filled(())) => std::thread::park_timeout(RETRY),
            Err(ErrorSending::ConsumerClosed(())) => return false,
        }
    }
    false
}
