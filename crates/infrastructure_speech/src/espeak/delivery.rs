//! Hands the blocks of the worker to the audio thread.

use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};

use concurrency::{ErrorSending, Producer};

use super::{MarkGeneration, MessageText, Shared};

// Keeps the exact message when the ring fills up; never drops samples due to backpressure before
// the deadline. The deadline measures lack of progress, not total synthesis time. Only this thread
// may park. Consumption, cutting and closing wake it. If there are no notices, the deadline ends
// the wait. The ring transfers ownership of the block and returns it if the send fails.
#[allow(clippy::large_types_passed_by_value)]
pub(super) fn send_pcm(
    producer: &mut Producer<MessageText>,
    mut correspondence: MessageText,
    (id, epoch): (u64, MarkGeneration),
    shared_value: &Shared,
    deadline: Duration,
) -> bool {
    let mut progress = shared_value.consumed_values.load(Ordering::Acquire);
    let mut desde = Instant::now();
    loop {
        if !shared_value.current_state(epoch) || shared_value.cancelled_request(id) {
            return false;
        }
        match producer.transmit_message(correspondence) {
            Ok(()) => return true,
            Err(ErrorSending::ConsumerClosed(_)) => return false,
            Err(ErrorSending::Filled(restored)) => {
                correspondence = restored;
                #[cfg(test)]
                shared_value.full_sends.fetch_add(1, Ordering::Release);
            }
        }
        let current_item = shared_value.consumed_values.load(Ordering::Acquire);
        if current_item != progress {
            progress = current_item;
            desde = Instant::now();
        }
        let remaining = deadline.saturating_sub(desde.elapsed());
        if remaining.is_zero() {
            // Only this order fails: the cut and the epoch have other writers.
            if shared_value.current_state(epoch) && !shared_value.cancelled_request(id) {
                shared_value.discard_notice(id).store(id, Ordering::Release);
            }
            return false;
        }
        thread::park_timeout(remaining);
    }
}
