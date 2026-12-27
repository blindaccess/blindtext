//! how much audio of the current generation may be ahead of the callback.
//!
//! without a limit, a long phrase fills the audio ring. on a cut, those blocks become obsolete but
//! keep occupying room until the callback withdraws them in its next cycle, and the new phrase
//! finds no place to write until then: the first new PCM loses a whole graph cycle. with a small
//! limit (about two cycles) the ring never fills with current audio, and after a cut there is
//! always room to write immediately; the callback, in the same cycle, discards what is obsolete and
//! copies what is new.
//!
//! the count is only the producer's plus a consumer counter, without locks:
//!
//! - the ring is a FIFO queue. the producer counts the blocks it sent (`enviados`) and in how many
//!   of them the current generation began (`desde`): everything before that is obsolete.
//! - the consumer counts each block it withdraws from the ring, current or not (`recibidos`, a
//!   shared atomic that only it writes).
//! - the current blocks still in the ring are `enviados - max(desde, recibidos)`.
//!
//! the partial that the callback already withdrew and is copying does not count: an error of one
//! block at most. the limit does not count the obsolete, so the ring must have room for the limit
//! of the old phrase and that of the new one; if several consecutive cuts fill the ring with
//! obsolete blocks, `escribir` waits for the callback again, as it did before this limit.

/// the producer's count. with no limit configured, it limits nothing.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Lead {
    delivered_items: u64,
    desde: u64,
    upper_bound: Option<u64>,
}

impl Lead {
    /// limits this number of current blocks ahead of the consumer.
    pub(super) fn bound(&mut self, blocks: usize) {
        self.upper_bound = Some(u64::try_from(blocks).unwrap_or(u64::MAX));
    }

    /// the producer sent a block.
    pub(super) fn delivered_message(&mut self) {
        self.delivered_items = self.delivered_items.saturating_add(1);
    }

    /// starts a new generation: everything sent so far is obsolete.
    pub(super) fn new_generation(&mut self) {
        self.desde = self.delivered_items;
    }

    /// current blocks that the consumer has not yet withdrawn from the ring.
    pub(super) fn currently_active(&self, incoming: u64) -> u64 {
        self.delivered_items
            .saturating_sub(self.desde.max(incoming))
    }

    /// there is already as much current audio ahead as the limit allows.
    pub(super) fn complete_item(&self, incoming: u64) -> bool {
        self.upper_bound
            .is_some_and(|upper_bound| self.currently_active(incoming) >= upper_bound)
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    #[test]
    fn without_limit_input_is_never_complete() {
        let mut lead = Lead::default();
        for _ in 0..1000 {
            lead.delivered_message();
        }
        assert!(!lead.complete_item(0));
    }

    #[test]
    fn limit_counts_sent_minus_received_bytes() {
        let mut lead = Lead::default();
        lead.bound(3);
        for _ in 0..2 {
            lead.delivered_message();
        }
        assert!(!lead.complete_item(0));
        lead.delivered_message();
        assert!(lead.complete_item(0));
        assert!(!lead.complete_item(1));
        assert_eq!(lead.currently_active(1), 2);
    }

    #[test]
    fn stale_entries_do_not_count_toward_limit() {
        let mut lead = Lead::default();
        lead.bound(2);
        lead.delivered_message();
        lead.delivered_message();
        assert!(lead.complete_item(0));
        lead.new_generation();
        assert_eq!(lead.currently_active(0), 0);
        assert!(!lead.complete_item(0));
        lead.delivered_message();
        lead.delivered_message();
        assert!(lead.complete_item(0));
        // the consumer withdraws the two obsolete ones and one current
        assert_eq!(lead.currently_active(3), 1);
        assert!(!lead.complete_item(3));
    }
}
