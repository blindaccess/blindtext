//! Last focus publication, with three slots and no waiting between producer and consumer.

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::Publication;

const PENDING: usize = 4;
const INDEX: usize = PENDING - 1;

struct Shared {
    slots: [Mutex<Option<Publication>>; 3],
    intermediate: AtomicUsize,
}

pub(super) struct EmitterRescue {
    shared_value: Arc<Shared>,
    own_property: usize,
}

pub(super) struct ReceiverRescue {
    shared_value: Arc<Shared>,
    own_property: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum ResultRescue {
    Saved,
    Replaced,
    Denied,
}

pub(super) fn create_rescue() -> (EmitterRescue, ReceiverRescue) {
    let shared_value = Arc::new(Shared {
        slots: std::array::from_fn(|_| Mutex::new(None)),
        intermediate: AtomicUsize::new(1),
    });
    (
        EmitterRescue {
            shared_value: Arc::clone(&shared_value),
            own_property: 0,
        },
        ReceiverRescue {
            shared_value,
            own_property: 2,
        },
    )
}

impl EmitterRescue {
    pub(super) fn publish_value(&mut self, publishing: Publication) -> ResultRescue {
        let Some(slot_index) = self.shared_value.slots.get(self.own_property) else {
            return ResultRescue::Denied;
        };
        let Ok(mut contents_value) = slot_index.try_lock() else {
            return ResultRescue::Denied;
        };
        *contents_value = Some(publishing);
        drop(contents_value);
        // Each end accesses only its own slot. The exchange hands its own slot to the middle
        // position and takes back the previous middle one; the write finished before the exchange.
        let previous = self
            .shared_value
            .intermediate
            .swap(self.own_property | PENDING, Ordering::AcqRel);
        self.own_property = previous & INDEX;
        if previous & PENDING == 0 {
            ResultRescue::Saved
        } else {
            ResultRescue::Replaced
        }
    }
}

impl ReceiverRescue {
    pub(super) fn record(&mut self) -> Option<Publication> {
        if self.shared_value.intermediate.load(Ordering::Acquire) & PENDING == 0 {
            return None;
        }
        // Only the consumer clears PENDIENTE. Even if the producer publishes between the read and
        // the exchange, this one receives the most recent publication and returns its previous
        // slot.
        let previous = self
            .shared_value
            .intermediate
            .swap(self.own_property, Ordering::AcqRel);
        self.own_property = previous & INDEX;
        self.shared_value
            .slots
            .get(self.own_property)?
            .try_lock()
            .ok()?
            .take()
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;
    use crate::event_channel::EventRaw;

    fn publishing(sequence_chain: u64) -> Publication {
        Publication {
            sequence_chain,
            loss_general: 0,
            input_event: EventRaw::copy_contents(&[]).unwrap(),
        }
    }

    #[test]
    fn preserves_latest_value_and_consumes_once() {
        let (mut emitter, mut receiver) = create_rescue();
        assert_eq!(emitter.publish_value(publishing(1)), ResultRescue::Saved);
        assert_eq!(emitter.publish_value(publishing(2)), ResultRescue::Replaced);
        assert_eq!(receiver.record().unwrap().sequence_chain, 2);
        assert!(receiver.record().is_none());
    }

    #[test]
    fn alternates_publication_and_consumption() {
        let (mut emitter, mut receiver) = create_rescue();
        for sequence_chain in 0..20 {
            assert_eq!(
                emitter.publish_value(publishing(sequence_chain)),
                ResultRescue::Saved
            );
            assert_eq!(receiver.record().unwrap().sequence_chain, sequence_chain);
        }
    }
}
