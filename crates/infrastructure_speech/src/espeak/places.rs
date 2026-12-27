//! The places that accepted phrases hold until none of their audio is left to read.
//!
//! The worker handles one phrase at a time and in order, so any message from a phrase proves that
//! the earlier ones have nothing left in the ring. Without that rule a phrase cut before its end
//! kept its place, and cutting every phrase used them all: the reader became silent for good.

use std::sync::atomic::Ordering;

use concurrency::Reading;

use super::{Espeak, MessageText};

impl Espeak {
    /// Whether a new phrase fits, after freeing what earlier phrases no longer need.
    pub(super) fn place_for(&mut self, id: u64) -> bool {
        if !self.has_place(id) {
            self.reclaim_places();
        }
        self.has_place(id)
    }

    // An identifier is free once its slot has neither unread audio nor an unread notice.
    fn has_place(&self, id: u64) -> bool {
        let slots = self.shared_value.discarded_items.len() as u64;
        let notice = self.shared_value.discard_notice(id).load(Ordering::Acquire);
        id - self.last_end <= slots && notice <= self.last_discard_notified
    }

    // Read messages until one still counts; a pending notice waits for the next synthesis.
    fn reclaim_places(&mut self) {
        let processed = self.shared_value.processed.load(Ordering::Acquire);
        if self.error_pending.is_none() {
            self.error_pending = self.collect_discard();
        }
        self.drop_obsolete_partial();
        // There are more slots than messages in a full ring, so this reaches its end.
        for _ in 0..self.shared_value.discarded_items.len() {
            if self.partial.is_some() {
                return;
            }
            match self.take_message() {
                Reading::Element(()) => {}
                Reading::Blank => {
                    self.last_end = self.last_end.max(processed);
                    return;
                }
                Reading::Disconnected => return,
            }
        }
    }

    /// Retires one worker message; audio that still counts becomes the partial block.
    pub(super) fn take_message(&mut self) -> Reading<()> {
        let message = match self.pcm.receive() {
            Reading::Element(message) => message,
            Reading::Blank => return Reading::Blank,
            Reading::Disconnected => return Reading::Disconnected,
        };
        // Only the worker reads this counter, to notice progress; it saturates instead of wrapping.
        let consumed = self.shared_value.consumed_values.load(Ordering::Relaxed);
        self.shared_value
            .consumed_values
            .store(consumed.saturating_add(1), Ordering::Release);
        self.wake.unpark();
        match message {
            MessageText::Pcm(block) => {
                self.release_places_before(block.id);
                if self.block_current(&block) {
                    self.partial = Some(block);
                    self.item_position = 0;
                }
            }
            MessageText::End(id, epoch) => {
                self.release_places_before(id);
                self.note_end(id, epoch);
            }
        }
        Reading::Element(())
    }

    // The worker keeps the order, so nothing older than this phrase remains in the ring.
    fn release_places_before(&mut self, id: u64) {
        self.last_end = self.last_end.max(id.saturating_sub(1));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use std::sync::atomic::Ordering;

    use application_layer::SpeechEngine;
    use domain::Priority;

    use super::super::test_suite::{block_in_epoch, receive_text, scenario};
    use super::super::{ErrorEngineSpeech, Espeak, SIZE_BLOCK};

    // Several times the places of the test engine.
    const PHRASES: u64 = 200;
    const SOUND: [f32; SIZE_BLOCK] = [0.5; SIZE_BLOCK];

    // Cut the phrase as a key does, and let the worker leave it.
    fn cut(engine: &Espeak, id: u64) {
        engine.control().cut_off().unwrap();
        engine.shared_value.processed.store(id, Ordering::Release);
    }

    #[test]
    fn cutting_every_phrase_never_silences_the_reader() {
        let (mut engine, mut orders, mut pcm) = scenario(4);
        // The ring always holds audio that nobody read, as with lines longer than its capacity.
        engine.budget = 4;
        for id in 1..=PHRASES {
            engine.launch("a long line", Priority::Interrupt).unwrap();
            let order = receive_text(&mut orders);
            for _ in 0..3 {
                pcm.transmit_message(block_in_epoch(order.id, order.epoch, &SOUND))
                    .unwrap();
            }
            let mut heard = [0.0; SIZE_BLOCK];
            assert_eq!(engine.synthesize(&mut heard).unwrap().samples, SIZE_BLOCK);
            assert_eq!(heard, SOUND);
            cut(&engine, id);
        }
    }

    #[test]
    fn phrases_cut_before_any_reading_free_their_places() {
        let (mut engine, mut orders, mut pcm) = scenario(4);
        engine.launch("a long line", Priority::Interrupt).unwrap();
        let order = receive_text(&mut orders);
        for _ in 0..16 {
            pcm.transmit_message(block_in_epoch(order.id, order.epoch, &SOUND))
                .unwrap();
        }
        cut(&engine, order.id);
        for id in 2..=PHRASES {
            engine.launch("a line", Priority::Interrupt).unwrap();
            receive_text(&mut orders);
            cut(&engine, id);
        }
    }

    #[test]
    fn reclaiming_keeps_audio_that_still_counts() {
        let (mut engine, mut orders, mut pcm) = scenario(4);
        let places = engine.shared_value.discarded_items.len() as u64;
        for _ in 0..places {
            engine.launch("queued", Priority::Enqueue).unwrap();
            let order = receive_text(&mut orders);
            if order.id == places {
                pcm.transmit_message(block_in_epoch(order.id, order.epoch, &SOUND))
                    .unwrap();
            }
        }
        engine.launch("last", Priority::Enqueue).unwrap();
        let mut heard = [0.0; SIZE_BLOCK];
        assert_eq!(engine.synthesize(&mut heard).unwrap().samples, SIZE_BLOCK);
        assert_eq!(heard, SOUND);
    }

    #[test]
    fn unread_notice_moves_to_the_next_reading_and_a_second_one_still_rejects() {
        let (mut engine, mut orders, _pcm) = scenario(4);
        let places = engine.shared_value.discarded_items.len() as u64;
        for _ in 0..places {
            engine.launch("queued", Priority::Enqueue).unwrap();
            receive_text(&mut orders);
        }
        for id in [1, 2] {
            engine
                .shared_value
                .discard_notice(id)
                .store(id, Ordering::Release);
        }
        engine
            .shared_value
            .processed
            .store(places, Ordering::Release);
        engine.launch("after one", Priority::Enqueue).unwrap();
        assert!(matches!(
            engine.launch("after two", Priority::Enqueue),
            Err(ErrorEngineSpeech::QueueFull)
        ));
        assert!(!engine.without_activity());
        for expected in [1, 2] {
            assert!(matches!(
                engine.synthesize(&mut []),
                Err(ErrorEngineSpeech::AnnouncementDiscarded { id }) if id == expected
            ));
        }
        engine.launch("after two", Priority::Enqueue).unwrap();
    }
}
