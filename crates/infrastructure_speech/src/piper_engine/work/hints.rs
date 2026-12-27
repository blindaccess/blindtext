//! Phrases that the reader expects to need next.

use concurrency::{Consumer, CounterGeneration};

use super::Order;

/// Phrases that may come next and the generation that keeps them wanted.
pub(super) struct Hints<'a> {
    pub(super) orders: &'a mut Consumer<Order>,
    pub(super) generations: &'a CounterGeneration,
}

impl Hints<'_> {
    // Only the newest hint matters, and only while no real order replaced it.
    pub(super) fn latest(&mut self) -> Option<Order> {
        let mut latest = None;
        while let concurrency::Reading::Element(order) = self.orders.receive() {
            latest = Some(order);
        }
        latest.filter(|order| self.generations.is_current_item(order.mark))
    }
}
