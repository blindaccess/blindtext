//! A notice that takes the place of the phrases that wait, without cutting the one that sounds.
//!
//! The voice prepares each phrase while the one before it sounds, so some of the ones that a notice
//! leaves out already have their audio in the ring. The thread that speaks and the one that plays
//! look at the same limit and skip them.

use std::sync::atomic::{AtomicU64, Ordering};

use super::Piper;

/// The orders that the last notice left out: all the ones before it, except the one that sounds.
#[derive(Debug, Default)]
pub(super) struct Replaced {
    kept: AtomicU64,
    notice: AtomicU64,
}

impl Replaced {
    // The exception goes first, so nobody sees the new limit with the old exception.
    fn leave_out(&self, kept: u64, notice: u64) {
        self.kept.store(kept, Ordering::Release);
        self.notice.store(notice, Ordering::Release);
    }

    /// Whether a notice left out this order. A phrase prepared in advance has no number.
    pub(super) fn drops(&self, id: u64) -> bool {
        let notice = self.notice.load(Ordering::Acquire);
        id != 0 && id < notice && id != self.kept.load(Ordering::Acquire)
    }
}

impl Piper {
    // Keep the order that sounds, or the first one that is left, and leave out the ones after it.
    pub(super) fn replace_waiting(&mut self, notice: u64) {
        let unfinished = self.processed_item.load(Ordering::Acquire) + 1;
        let front = self.pcm.front_order(self.mark_audio);
        let mut kept = front.unwrap_or(unfinished).max(self.first_entry);
        let replaced = &self.pcm.replaced;
        while replaced.drops(kept) {
            kept += 1;
        }
        replaced.leave_out(kept, notice);
    }
}

#[cfg(test)]
mod test_suite {
    use super::Replaced;

    #[test]
    fn a_notice_leaves_out_everything_but_what_sounds() {
        let replaced = Replaced::default();
        assert!((0..9).all(|id| !replaced.drops(id)));
        replaced.leave_out(4, 7);
        let dropped =
            |replaced: &Replaced| (0..10).filter(|id| replaced.drops(*id)).collect::<Vec<_>>();
        assert_eq!(dropped(&replaced), [1, 2, 3, 5, 6]);
        replaced.leave_out(7, 9);
        assert_eq!(dropped(&replaced), [1, 2, 3, 4, 5, 6, 8]);
    }
}
