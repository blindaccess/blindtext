//! cancellation generations that never make an old mark current again.

use std::sync::atomic::{AtomicU64, Ordering};

/// the last mark of a counter. The number after it has no mark, so a slot can tell it from empty.
const LAST_MARK: u64 = u64::MAX - 1;

/// the number after this one, if it is of a mark.
fn following(number: u64) -> Option<u64> {
    number.checked_add(1).filter(|next| *next <= LAST_MARK)
}

/// mark captured when starting work; only the counter can issue it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MarkGeneration(u64);

/// a place for one mark, which another thread compares with the current one.
///
/// what a late thread writes there about an old mark says nothing of the new one.
#[derive(Debug, Default)]
pub struct MarkSlot(AtomicU64);

impl MarkSlot {
    /// leaves this mark in the place of any other one.
    pub fn put(&self, mark: MarkGeneration) {
        // zero is the empty place, and no mark is so high that this goes back to it
        self.0.store(mark.0.saturating_add(1), Ordering::Relaxed);
    }

    /// leaves the place empty.
    pub fn clear(&self) {
        self.0.store(0, Ordering::Relaxed);
    }

    /// whether the place has this mark.
    #[must_use]
    pub fn has(&self, mark: MarkGeneration) -> bool {
        self.0.load(Ordering::Relaxed).checked_sub(1) == Some(mark.0)
    }

    /// whether the place has this mark or an earlier one of the same counter.
    #[must_use]
    pub fn is_reached_by(&self, mark: MarkGeneration) -> bool {
        let kept = self.0.load(Ordering::Relaxed).checked_sub(1);
        kept.is_some_and(|kept| kept <= mark.0)
    }
}

/// result of advancing only if the mark is still the current one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgressGeneration {
    /// the current mark advanced exactly once.
    AdvancedStage(MarkGeneration),
    /// the mark was no longer current when advancing was attempted.
    MarkObsolete,
    /// the counter is already at its maximum value and cannot advance.
    Exhausted,
}

/// shared counter; it is initialized before the threads that use it.
///
/// after the last mark it stops issuing marks; the caller must stop or reinitialize the whole
/// session, without keeping old marks. It does not wrap around to zero.
#[derive(Debug, Default)]
pub struct CounterGeneration(AtomicU64);

impl CounterGeneration {
    #[must_use]
    pub const fn new() -> Self {
        Self(AtomicU64::new(0))
    }

    #[must_use]
    pub fn current(&self) -> MarkGeneration {
        MarkGeneration(self.0.load(Ordering::Acquire))
    }

    /// advances only once if `mark` is still current.
    ///
    /// the mark must come from this counter and from the same session. Under contention only one
    /// caller can advance from a mark; the others get `MarkObsolete`. There are no retries.
    #[must_use]
    pub fn advance_from(&self, mark: MarkGeneration) -> ProgressGeneration {
        let Some(next) = following(mark.0) else {
            return if self.0.load(Ordering::Acquire) == mark.0 {
                ProgressGeneration::Exhausted
            } else {
                ProgressGeneration::MarkObsolete
            };
        };

        match self
            .0
            .compare_exchange(mark.0, next, Ordering::AcqRel, Ordering::Acquire)
        {
            Ok(_) => ProgressGeneration::AdvancedStage(MarkGeneration(next)),
            Err(_) => ProgressGeneration::MarkObsolete,
        }
    }

    /// invalidates all previous marks; `None` indicates definitive exhaustion. The atomic operation
    /// is lock-free; it may retry if writers compete.
    #[must_use]
    pub fn move_ahead(&self) -> Option<MarkGeneration> {
        self.0
            .try_update(Ordering::AcqRel, Ordering::Acquire, following)
            .ok()
            .map(|previous| MarkGeneration(previous + 1))
    }

    /// the mark must come from this counter and from the same session.
    #[must_use]
    pub fn is_current_item(&self, mark: MarkGeneration) -> bool {
        self.current() == mark
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::*;

    #[test]
    fn conditional_advance_occurs_once_from_current_marker() {
        let counter = CounterGeneration::new();
        let starting = counter.current();
        let ProgressGeneration::AdvancedStage(advanced) = counter.advance_from(starting) else {
            panic!("la marca inicial debía avanzar");
        };
        assert_eq!(counter.current(), advanced);
        assert_eq!(
            counter.advance_from(starting),
            ProgressGeneration::MarkObsolete
        );
    }

    #[test]
    fn exhausted_conditional_advance_does_not_wrap_and_detects_stale_mark() {
        let counter = CounterGeneration(AtomicU64::new(LAST_MARK));
        let last_item = counter.current();
        assert_eq!(
            counter.advance_from(last_item),
            ProgressGeneration::Exhausted
        );
        assert_eq!(counter.current(), last_item);

        let stale_item = MarkGeneration(LAST_MARK - 1);
        assert_eq!(
            counter.advance_from(stale_item),
            ProgressGeneration::MarkObsolete
        );
    }

    #[test]
    fn conditional_advance_with_same_mark_has_one_winner_across_two_threads() {
        let counter = CounterGeneration::new();
        let mark = counter.current();
        let barrier = std::sync::Barrier::new(2);
        let (first_element, second_item) = std::thread::scope(|scope_range| {
            let threadlet = scope_range.spawn(|| {
                barrier.wait();
                counter.advance_from(mark)
            });
            barrier.wait();
            let outcome = counter.advance_from(mark);
            (threadlet.join().unwrap(), outcome)
        });
        let results = [first_element, second_item];
        assert_eq!(
            results
                .iter()
                .filter(|outcome| matches!(outcome, ProgressGeneration::AdvancedStage(_)))
                .count(),
            1
        );
        assert_eq!(
            results
                .iter()
                .filter(|outcome| **outcome == ProgressGeneration::MarkObsolete)
                .count(),
            1
        );
    }

    #[test]
    fn change_invalidates_old_work_and_preserves_current_work() {
        let counter = CounterGeneration::new();
        let former = counter.current();
        let new_item = counter.move_ahead().unwrap();
        assert!(!counter.is_current_item(former));
        assert!(counter.is_current_item(new_item));
    }

    #[test]
    fn exhaustion_does_not_reuse_markers_or_overflow() {
        let counter = CounterGeneration(AtomicU64::new(LAST_MARK - 1));
        let previous = counter.current();
        let last_item = counter.move_ahead().unwrap();
        assert!(!counter.is_current_item(previous));
        assert_eq!(counter.move_ahead(), None);
        assert_eq!(counter.move_ahead(), None);
        assert!(counter.is_current_item(last_item));
    }

    // A slot knows every mark that a counter gives, the last one too.
    #[test]
    fn a_slot_has_the_last_marks_of_a_counter() {
        let counter = CounterGeneration(AtomicU64::new(LAST_MARK - 2));
        let slot = MarkSlot::default();
        let mut given = 0;
        while let Some(mark) = counter.move_ahead() {
            assert!(!slot.has(mark));
            slot.put(mark);
            assert!(slot.has(mark) && slot.is_reached_by(mark));
            slot.clear();
            assert!(!slot.has(mark) && !slot.is_reached_by(mark));
            given += 1;
        }
        assert_eq!(given, 2);
        assert_eq!(
            counter.advance_from(counter.current()),
            ProgressGeneration::Exhausted
        );
    }

    #[test]
    fn concurrent_emitters_get_distinct_markers() {
        let counter = CounterGeneration::new();
        let marks = std::thread::scope(|scope_range| {
            let tasks: Vec<_> = (0..4)
                .map(|_| {
                    scope_range.spawn(|| {
                        (0..1000)
                            .map(|_| counter.move_ahead().unwrap().0)
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            tasks
                .into_iter()
                .flat_map(|task| task.join().unwrap())
                .collect::<std::collections::BTreeSet<_>>()
        });
        assert_eq!(marks.len(), 4000);
        assert_eq!(counter.current().0, 4000);
    }
}
