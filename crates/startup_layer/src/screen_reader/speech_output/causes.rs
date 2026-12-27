//! Which cause each order of the voice has, and who waits for its first sound.

use std::sync::Arc;

use super::super::frame_state::NoticeFrame;

/// Recent orders whose cause is remembered; the engine's time log is of the same order.
const COMMANDS_RECORDADAS: usize = 256;

pub(super) struct OrderCauses {
    /// The cause of the next order the engine accepts; zero if nobody attributed it.
    pub(super) next: u32,
    /// The cause of each accepted order, by order number: `(orden, causa)`.
    orders: [(u64, u32); COMMANDS_RECORDADAS],
    /// The notices that wait for the first sound of a phrase.
    first_sounds: Vec<Arc<NoticeFrame>>,
}

impl Default for OrderCauses {
    fn default() -> Self {
        Self {
            next: 0,
            orders: [(0, 0); COMMANDS_RECORDADAS],
            first_sounds: Vec::new(),
        }
    }
}

impl OrderCauses {
    pub(super) fn of_order(&self, order: u64) -> u32 {
        let (remembered_value, cause) = self.orders[place_of(order)];
        if remembered_value == order { cause } else { 0 }
    }

    // Give the next cause to an order that the engine took.
    pub(super) fn note(&mut self, order: u64) {
        self.orders[place_of(order)] = (order, std::mem::take(&mut self.next));
    }

    pub(super) fn watch(&mut self, notice: Arc<NoticeFrame>) {
        self.first_sounds.push(notice);
    }

    // The phrases of every other cause were cut, so they will not sound.
    pub(super) fn keep_first_sound(&self, cause: u32) {
        for notice in &self.first_sounds {
            notice.keep_only(cause);
        }
    }
}

fn place_of(order: u64) -> usize {
    usize::try_from(order).unwrap_or(0) % COMMANDS_RECORDADAS
}
