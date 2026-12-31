//! The orders that wait their turn and that nobody would say again.

use std::collections::VecDeque;

/// Orders that wait at the same time. The engine takes fewer.
const ORDERS: usize = 8;

/// The numbers of those orders, from the first one to the last one.
pub(super) struct Unrepeated(VecDeque<u64>);

impl Default for Unrepeated {
    fn default() -> Self {
        Self(VecDeque::with_capacity(ORDERS))
    }
}

impl Unrepeated {
    /// Note an order that goes after the others.
    pub(super) fn add(&mut self, order: u64) {
        if self.0.len() == ORDERS {
            self.0.pop_front();
        }
        self.0.push_back(order);
    }

    /// An order sounds or ended without sound, so it does not wait, nor the ones before.
    pub(super) fn reach(&mut self, order: u64) {
        self.0.retain(|waiting| *waiting > order);
    }

    /// An order failed. The engine tells it before the sound of the ones that go first.
    pub(super) fn drop_failed(&mut self, order: u64) {
        self.0.retain(|waiting| *waiting != order);
    }

    /// Everything was cut.
    pub(super) fn forget(&mut self) {
        self.0.clear();
    }

    /// Whether some order still waits.
    pub(super) fn is_waiting(&self) -> bool {
        !self.0.is_empty()
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    // The third order fails while the first one sounds, and the notice in the middle still waits.
    #[test]
    fn a_failure_ahead_of_time_does_not_start_the_others() {
        let mut orders = Unrepeated::default();
        assert!(!orders.is_waiting());
        orders.add(1);
        orders.add(2);
        orders.add(3);
        orders.reach(1);
        orders.drop_failed(3);
        assert!(orders.is_waiting());
        orders.reach(2);
        assert!(!orders.is_waiting());
    }

    // A later order that sounds proves that the ones before do not wait, and a cut leaves nothing.
    #[test]
    fn what_was_passed_or_cut_does_not_wait() {
        let mut orders = Unrepeated::default();
        (1..=20).for_each(|order| orders.add(order));
        assert_eq!(orders.0.len(), ORDERS);
        orders.reach(20);
        assert!(!orders.is_waiting());
        orders.add(21);
        orders.forget();
        assert!(!orders.is_waiting());
    }
}
