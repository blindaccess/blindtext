//! Phrases that the reader expects to need next.

use concurrency::{Consumer, CounterGeneration};

use super::Order;

/// Phrases that may come next and the generation that keeps them wanted.
pub(super) struct Hints<'a> {
    pub(super) orders: &'a mut Consumer<Order>,
    pub(super) generations: &'a CounterGeneration,
    /// The newest one, until it is prepared or replaced.
    pub(super) waiting: Option<Order>,
}

impl Hints<'_> {
    // Only the newest hint matters, and only while no real order replaced it. An order that came
    // meanwhile goes first, and the hint waits for it.
    pub(super) fn latest(&mut self, audible: &Consumer<Order>) -> Option<Order> {
        while let concurrency::Reading::Element(order) = self.orders.receive() {
            self.waiting = Some(order);
        }
        if audible.there_is_pending() {
            return None;
        }
        let latest = self.waiting.take()?;
        self.generations
            .is_current_item(latest.mark)
            .then_some(latest)
    }
}

#[cfg(test)]
mod test_suite {
    use concurrency::{CounterGeneration, Reading, create_ring};

    use super::{Hints, Order};

    // An order that arrives together with a hint is said before the hint is prepared.
    #[test]
    #[allow(clippy::unwrap_used)]
    fn an_audible_order_goes_before_the_hint_that_came_after_it() {
        let (mut send_order, mut audible) = create_ring::<Order>(4).unwrap();
        let (mut send_hint, mut orders) = create_ring::<Order>(4).unwrap();
        let generations = CounterGeneration::new();
        let mark = generations.current_item();
        let mut hints = Hints {
            orders: &mut orders,
            generations: &generations,
            waiting: None,
        };
        send_order
            .transmit_message(Order::blank(1, mark))
            .ok()
            .unwrap();
        send_hint
            .transmit_message(Order::blank(2, mark))
            .ok()
            .unwrap();
        assert!(hints.latest(&audible).is_none());
        assert!(matches!(audible.receive(), Reading::Element(order) if order.id == 1));
        assert_eq!(hints.latest(&audible).map(|order| order.id), Some(2));
        assert!(hints.latest(&audible).is_none());
    }
}
