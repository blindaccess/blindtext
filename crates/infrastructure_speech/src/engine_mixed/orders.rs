//! Bounded queue of orders for the mixed engine; it does not run or cut engines.

use std::collections::VecDeque;
use std::fmt::Write as _;

use concurrency::MarkGeneration;
use domain::{Priority, TextFixed};

use crate::ErrorEngineSpeech;
use crate::phonemes::LIMIT_TEXT as MAXIMUM_TEXT;

const CAPACITY: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TypeOrder {
    QuickPath,
    Reading,
}

#[derive(Debug)]
pub(super) struct OrderMixed {
    pub(super) id: u64,
    pub(super) mark: MarkGeneration,
    pub(super) value_type: TypeOrder,
    spoken_text: TextFixed<MAXIMUM_TEXT>,
}

impl OrderMixed {
    pub(super) fn spoken_text(&self) -> &str {
        self.spoken_text.as_str()
    }
}

/// Pending only: the adapter keeps the active order and controls its cut.
pub(super) struct QueueMixed {
    orders: VecDeque<OrderMixed>,
    last_id: u64,
}

impl QueueMixed {
    pub(super) fn new_instance() -> Self {
        Self {
            orders: VecDeque::with_capacity(CAPACITY),
            last_id: 0,
        }
    }

    /// Checks everything that could prevent admission without modifying the queue. The capacity
    /// counts only orders with the current mark. The caller checks `Baja` against the active order
    /// and the pending ones before performing the cut.
    pub(super) fn validate_admission(
        &self,
        spoken_text: &str,
        mark: MarkGeneration,
    ) -> Result<(), ErrorEngineSpeech> {
        self.validate_input(spoken_text)?;
        if self
            .orders
            .iter()
            .filter(|order| order.mark == mark)
            .count()
            == CAPACITY
        {
            return Err(ErrorEngineSpeech::QueueFull);
        }
        Ok(())
    }

    /// Validates before modifying pending items. `Baja` rejects an occupied queue; the activity of
    /// the engine in progress must be checked by the adapter.
    pub(super) fn admit(
        &mut self,
        value_type: TypeOrder,
        spoken_text: &str,
        precedence: Priority,
        mark: MarkGeneration,
    ) -> Result<u64, ErrorEngineSpeech> {
        // eSpeak checks Baja occupied before capacity, but after the text and ID.
        self.validate_input(spoken_text)?;
        if precedence == Priority::Removal && self.orders.iter().any(|order| order.mark == mark) {
            return Err(ErrorEngineSpeech::Busy);
        }
        self.validate_admission(spoken_text, mark)?;
        self.drop_stale(mark);
        if precedence == Priority::Interrupt {
            self.clean_up();
        }
        let id = self.last_id + 1;
        let mut contents_value = TextFixed::new_item();
        // TextoFijo never fails, and the input was already measured in bytes.
        let _ = contents_value.write_str(spoken_text);
        self.orders.push_back(OrderMixed {
            id,
            mark,
            value_type,
            spoken_text: contents_value,
        });
        self.last_id = id;
        Ok(id)
    }

    pub(super) fn validate_input(&self, spoken_text: &str) -> Result<(), ErrorEngineSpeech> {
        self.last_id
            .checked_add(1)
            .ok_or(ErrorEngineSpeech::IdentifiersExhausted)?;
        if spoken_text.len() > MAXIMUM_TEXT {
            return Err(ErrorEngineSpeech::TextLong);
        }
        if spoken_text.as_bytes().contains(&0) {
            return Err(ErrorEngineSpeech::TextWithNul);
        }
        Ok(())
    }

    pub(super) fn following(&mut self, mark: MarkGeneration) -> Option<OrderMixed> {
        self.drop_stale(mark);
        self.orders.pop_front()
    }

    pub(super) fn drop_stale(&mut self, mark: MarkGeneration) {
        self.orders.retain(|order| order.mark == mark);
    }

    /// Drop the orders that wait, except the first ones.
    pub(super) fn keep_first(&mut self, kept: usize) {
        self.orders.truncate(kept);
    }

    pub(super) fn clean_up(&mut self) {
        self.orders.clear();
    }

    pub(super) fn has_pending_items(&self) -> bool {
        !self.orders.is_empty()
    }

    pub(super) fn last_id(&self) -> u64 {
        self.last_id
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use concurrency::CounterGeneration;
    use domain::Priority;

    use super::{CAPACITY, ErrorEngineSpeech, MAXIMUM_TEXT, QueueMixed, TypeOrder};

    #[test]
    fn fifo_mixes_types_and_preserves_identity() {
        let mark = CounterGeneration::new_item().current_item();
        let mut pending_queue = QueueMixed::new_instance();
        assert_eq!(
            pending_queue
                .admit(TypeOrder::QuickPath, "uno", Priority::Enqueue, mark)
                .unwrap(),
            1
        );
        assert_eq!(
            pending_queue
                .admit(TypeOrder::Reading, "año", Priority::Enqueue, mark)
                .unwrap(),
            2
        );
        let first_element = pending_queue.following(mark).unwrap();
        assert_eq!(
            (
                first_element.id,
                first_element.value_type,
                first_element.spoken_text()
            ),
            (1, TypeOrder::QuickPath, "uno")
        );
        let second_item = pending_queue.following(mark).unwrap();
        assert_eq!(
            (
                second_item.id,
                second_item.value_type,
                second_item.spoken_text()
            ),
            (2, TypeOrder::Reading, "año")
        );
        assert!(!pending_queue.has_pending_items());
        assert_eq!(pending_queue.last_id(), 2);
    }

    #[test]
    fn saturation_preserves_queue_and_identity_even_on_interruption() {
        let mark = CounterGeneration::new_item().current_item();
        let mut pending_queue = QueueMixed::new_instance();
        for _ in 0..CAPACITY {
            pending_queue
                .admit(TypeOrder::QuickPath, "uno", Priority::Enqueue, mark)
                .unwrap();
        }
        assert!(matches!(
            pending_queue.validate_admission("nuevo", mark),
            Err(ErrorEngineSpeech::QueueFull)
        ));
        assert!(matches!(
            pending_queue.admit(TypeOrder::Reading, "nuevo", Priority::Interrupt, mark),
            Err(ErrorEngineSpeech::QueueFull)
        ));
        assert!(matches!(
            pending_queue.admit(TypeOrder::Reading, "nuevo", Priority::Removal, mark),
            Err(ErrorEngineSpeech::Busy)
        ));
        assert_eq!(pending_queue.last_id(), 4);
        assert_eq!(pending_queue.following(mark).unwrap().id, 1);
    }

    #[test]
    fn replacement_and_interrupt_remove_pending_without_reusing_ids() {
        let mark = CounterGeneration::new_item().current_item();
        let mut pending_queue = QueueMixed::new_instance();
        pending_queue
            .admit(TypeOrder::QuickPath, "uno", Priority::Enqueue, mark)
            .unwrap();
        pending_queue
            .admit(TypeOrder::Reading, "dos", Priority::Enqueue, mark)
            .unwrap();
        pending_queue.keep_first(1);
        pending_queue
            .admit(TypeOrder::QuickPath, "tres", Priority::Replace, mark)
            .unwrap();
        assert_eq!(pending_queue.following(mark).unwrap().id, 1);
        assert_eq!(pending_queue.following(mark).unwrap().id, 3);
        assert!(pending_queue.following(mark).is_none());
        pending_queue
            .admit(TypeOrder::Reading, "cuatro", Priority::Enqueue, mark)
            .unwrap();
        pending_queue
            .admit(TypeOrder::QuickPath, "cinco", Priority::Interrupt, mark)
            .unwrap();
        assert_eq!(pending_queue.following(mark).unwrap().id, 5);
        pending_queue.clean_up();
        assert_eq!(pending_queue.last_id(), 5);
    }

    #[test]
    fn cutoff_discards_stale_mark_and_frees_capacity() {
        let counter = CounterGeneration::new_item();
        let previous = counter.current_item();
        let mut pending_queue = QueueMixed::new_instance();
        for _ in 0..CAPACITY {
            pending_queue
                .admit(TypeOrder::QuickPath, "viejo", Priority::Enqueue, previous)
                .unwrap();
        }
        let new_instance = counter.move_ahead().unwrap();
        assert!(
            pending_queue
                .validate_admission("nuevo", new_instance)
                .is_ok()
        );
        pending_queue
            .admit(TypeOrder::Reading, "nuevo", Priority::Enqueue, new_instance)
            .unwrap();
        assert_eq!(pending_queue.following(new_instance).unwrap().id, 5);
        assert!(pending_queue.following(new_instance).is_none());
    }

    #[test]
    fn invalid_input_or_exhausted_id_leaves_queue_unchanged() {
        let mark = CounterGeneration::new_item().current_item();
        let mut pending_queue = QueueMixed::new_instance();
        pending_queue
            .admit(TypeOrder::QuickPath, "vigente", Priority::Enqueue, mark)
            .unwrap();
        assert!(matches!(
            pending_queue.validate_admission("a\0b", mark),
            Err(ErrorEngineSpeech::TextWithNul)
        ));
        assert!(matches!(
            pending_queue.admit(
                TypeOrder::Reading,
                &"x".repeat(MAXIMUM_TEXT + 1),
                Priority::Interrupt,
                mark
            ),
            Err(ErrorEngineSpeech::TextLong)
        ));
        assert_eq!(pending_queue.last_id(), 1);
        assert_eq!(
            pending_queue.following(mark).unwrap().spoken_text(),
            "vigente"
        );
        pending_queue.last_id = u64::MAX;
        assert!(matches!(
            pending_queue.validate_admission("correcto", mark),
            Err(ErrorEngineSpeech::IdentifiersExhausted)
        ));
    }
}
