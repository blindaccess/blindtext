//! Bounded publication of an order's failures.

use concurrency::ErrorSending;

use super::super::pcm::MessagePcm;
use super::{ErrorPiperEngine, Order, RETRY, StateThread, wake_consumer};

pub(super) fn publish_failure(
    current_status: &mut StateThread<'_>,
    order: &Order,
    error: ErrorPiperEngine,
) {
    let mut failure = MessagePcm::Failure {
        mark: order.mark,
        error: ErrorPiperEngine::AnnouncementFailed {
            id: order.id,
            source_object: Box::new(error),
        },
    };
    while current_status.is_wanted(order.mark) {
        match current_status.pcm.send_failure(failure) {
            Ok(()) => {
                wake_consumer(current_status);
                return;
            }
            Err(ErrorSending::ConsumerClosed(_)) => return,
            Err(ErrorSending::Filled(returned)) => failure = returned,
        }
        current_status.pcm.announce_wait(true);
        wake_consumer(current_status);
        std::thread::park_timeout(RETRY);
        current_status.pcm.announce_wait(false);
    }
}
