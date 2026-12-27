//! The validity of a block of the order and the engine's pending activity.

use super::{Espeak, ProcessingBlock};

impl Espeak {
    /// The block belongs to the current generation and was not cancelled or discarded. Check at
    /// each boundary; do not store validity between receiving and copying PCM.
    pub(super) fn block_current(&self, block_segment: &ProcessingBlock) -> bool {
        self.shared_value.current_state(block_segment.epoch)
            && !self.cutoff.stops(block_segment.id)
            && !self.shared_value.discarded(block_segment.id)
    }

    /// No orders left to process and no PCM to deliver: any silence that comes is the end.
    pub(super) fn without_activity(&self) -> bool {
        // An unread error keeps the reader reading, or its place would never be free again.
        self.error_pending.is_none()
            && (self
                .last_epoch
                .is_some_and(|epoch| !self.shared_value.current_state(epoch))
                || self.last_entry == 0
                || self.cutoff.stops(self.last_entry)
                || self.last_end >= self.last_entry)
    }

    /// The order that is being read, or the first one that waits if none is.
    pub(super) fn next_to_sound(&self, start_epoch: u64) -> u64 {
        let mut id = (self.last_end + 1).max(start_epoch);
        // one that failed has no sound, also while its last audio waits to be taken out
        while id <= self.last_entry && (self.cutoff.stops(id) || self.shared_value.discarded(id)) {
            id += 1;
        }
        id
    }

    /// The next publication review number, two by two.
    pub(super) fn next_review(&self) -> Result<u64, super::ErrorEngineSpeech> {
        self.audit
            .checked_add(2)
            .ok_or(super::ErrorEngineSpeech::IdentifiersExhausted)
    }

    pub(super) fn discard_start_obsolete(&mut self) {
        if self.tracking.new_instance.is_some_and(|(id, epoch)| {
            !self.shared_value.current_state(epoch)
                || self.cutoff.stops(id)
                || self.shared_value.discarded(id)
        }) {
            self.tracking.new_instance = None;
        }
    }

    // Drop a block whose phrase was cut while it was being copied.
    pub(super) fn drop_obsolete_partial(&mut self) -> bool {
        let obsolete = self
            .partial
            .as_ref()
            .is_some_and(|block_segment| !self.block_current(block_segment));
        if obsolete {
            self.partial = None;
            self.item_position = 0;
        }
        obsolete
    }

    /// Copies a current partial and returns whether there is room to keep draining.
    pub(super) fn process_partial(
        &mut self,
        destination: &mut [f32],
        written_items: &mut usize,
    ) -> bool {
        if self.drop_obsolete_partial() {
            return true;
        }
        if !self.prepare_start(*written_items, destination.is_empty()) {
            return false;
        }
        let Some(block_segment) = self.partial.as_ref() else {
            return false;
        };
        let quantity = (block_segment.sequence_length - self.item_position)
            .min(destination.len() - *written_items);
        destination[*written_items..*written_items + quantity].copy_from_slice(
            &block_segment.samples[self.item_position..self.item_position + quantity],
        );
        *written_items += quantity;
        self.item_position += quantity;
        if self.item_position == block_segment.sequence_length {
            self.partial = None;
            self.item_position = 0;
        }
        *written_items < destination.len()
    }

    pub(super) fn prepare_start(&mut self, written_items: usize, destination_empty: bool) -> bool {
        let Some(block_segment) = self.partial.as_ref() else {
            return false;
        };
        if destination_empty {
            return false;
        }
        let id = block_segment.id;
        let epoch = block_segment.epoch;
        if id != self.tracking.last_entry {
            if self.tracking.separate && written_items > 0 {
                return false;
            }
            self.note_order(id, epoch);
        }
        true
    }

    /// Notes the step to a new order when the delivered block is from another order.
    pub(super) fn note_order(&mut self, id: u64, epoch: super::MarkGeneration) {
        if id != self.tracking.last_entry {
            self.tracking.last_entry = id;
            self.tracking.new_instance = Some((id, epoch));
        }
    }

    /// Notes the end of the order if it belongs to the current generation.
    pub(super) fn note_end(&mut self, id: u64, epoch: super::MarkGeneration) {
        if self.shared_value.current_state(epoch) {
            self.last_end = self.last_end.max(id);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use application_layer::SpeechEngine;
    use domain::Priority;

    use super::super::test_suite::{block_segment, epoch_initial, scenario};
    use super::super::{Espeak, MessageText};

    // Read what the engine has, one order at a time.
    fn read(engine: &mut Espeak, length: usize) -> Vec<f32> {
        let mut samples = vec![0.0; length];
        let read = engine.synthesize_per_order(&mut samples).unwrap().samples;
        samples.truncate(read);
        samples
    }

    // The worker is ahead: it ended the phrase that sounds and prepared the one after it.
    #[test]
    fn a_notice_waits_for_the_phrase_that_sounds_and_skips_the_next() {
        let (mut engine, _orders, mut pcm) = scenario(4);
        engine.launch("suena", Priority::Enqueue).unwrap();
        engine.launch("espera", Priority::Enqueue).unwrap();
        for (id, sample) in [(1, 0.1), (2, 0.2)] {
            pcm.transmit_message(block_segment(id, &[sample; 2]))
                .unwrap();
            pcm.transmit_message(MessageText::End(id, epoch_initial()))
                .unwrap();
        }
        assert_eq!(read(&mut engine, 1), [0.1]);
        engine.launch("ventana", Priority::Replace).unwrap();
        pcm.transmit_message(block_segment(3, &[0.3])).unwrap();
        pcm.transmit_message(MessageText::End(3, epoch_initial()))
            .unwrap();
        assert_eq!(read(&mut engine, 4), [0.1]);
        assert_eq!(read(&mut engine, 4), [0.3]);
        assert!(engine.without_activity());
    }

    // Between two phrases nothing sounds, so the next one is the one that stays.
    #[test]
    fn a_notice_does_not_lose_a_phrase_that_is_about_to_sound() {
        let (mut engine, _orders, mut pcm) = scenario(4);
        engine.launch("terminó", Priority::Enqueue).unwrap();
        pcm.transmit_message(MessageText::End(1, epoch_initial()))
            .unwrap();
        assert_eq!(read(&mut engine, 4), [0.0; 0]);
        engine.launch("foco", Priority::Enqueue).unwrap();
        engine.launch("ventana", Priority::Replace).unwrap();
        engine.launch("otra ventana", Priority::Replace).unwrap();
        let cancelled = [2, 3, 4].map(|id| engine.shared_value.cancelled_request(id));
        assert_eq!(cancelled, [false, true, false]);
    }
}
