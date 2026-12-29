//! Says simultaneous changes in the order of the page.
//!
//! A browser reports them in an order of its own. Each change also asks its own questions, and the
//! answers of the last one may come first.

use std::cmp::Ordering;
use std::time::{Duration, Instant};

use domain::{LiveChange, ObjectId};

/// Changes that are resolved at once, such as the errors of a form.
pub const CAPACITY: usize = 16;
/// How long a phrase waits for an earlier change that takes longer to resolve.
const LONGEST_HOLD: Duration = Duration::from_millis(250);

/// The place of a change among those that are being resolved.
#[derive(Clone, Copy, Debug)]
pub struct Turn {
    /// The place among the changes that arrived.
    pub order: u64,
    /// The object that tells where the change is in the page, if it is known.
    pub place: Option<ObjectId>,
    /// Its object was known to be a live region when it came.
    pub is_sure: bool,
    pub stage: Stage,
}

/// How far a change is from being said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Free,
    /// Its phrase is still unknown.
    Asking {
        /// The object whose words are being asked, once its page is known.
        part: Option<ObjectId>,
        kind: Option<LiveChange>,
        /// Nobody knows yet if the page wants to tell the change.
        in_doubt: bool,
    },
    /// Its phrase is known, and something around it may be secret.
    Held {
        part: ObjectId,
    },
    /// Its phrase waits for its turn since then.
    Ready {
        part: ObjectId,
        since: Instant,
    },
}

impl Turn {
    /// A place that nobody uses.
    pub const FREE: Self = Self {
        order: 0,
        place: None,
        is_sure: false,
        stage: Stage::Free,
    };

    /// Until when the phrase may wait for its turn.
    #[must_use]
    pub fn last_wait(&self) -> Option<Instant> {
        match self.stage {
            Stage::Ready { since, .. } => Some(since + LONGEST_HOLD),
            Stage::Free | Stage::Asking { .. } | Stage::Held { .. } => None,
        }
    }

    const fn is_free(&self) -> bool {
        matches!(self.stage, Stage::Free)
    }

    // Tell whether the phrase of the change is still unknown, or cannot be said yet.
    const fn is_resolving(&self) -> bool {
        matches!(self.stage, Stage::Asking { .. } | Stage::Held { .. })
    }

    // The object whose words are ready to be said.
    const fn said_part(&self) -> Option<ObjectId> {
        match self.stage {
            Stage::Ready { part, .. } => Some(part),
            Stage::Free | Stage::Asking { .. } | Stage::Held { .. } => None,
        }
    }

    // The object whose words are being asked, or cannot be said yet.
    const fn asked_part(&self) -> Option<ObjectId> {
        match self.stage {
            Stage::Asking { part, .. } => part,
            Stage::Held { part } => Some(part),
            Stage::Free | Stage::Ready { .. } => None,
        }
    }

    // Tell whether it only waits to know if its page wants to hear a removal.
    const fn holds_removal(&self) -> bool {
        matches!(
            self.stage,
            Stage::Asking {
                kind: Some(LiveChange::Removal),
                ..
            }
        )
    }

    // Tell whether it is still to be known if the page wants to tell this change.
    const fn is_in_doubt(&self) -> bool {
        !self.is_sure && matches!(self.stage, Stage::Asking { in_doubt: true, .. })
    }
}

/// Finds a free place, or else the one of a removal that can leave it to a change with content: first one
/// that nobody knows yet if the page wants to tell, and for what is surely live, any of them.
#[must_use]
pub fn free_turn(turns: &[Turn], kind: LiveChange, is_sure: bool) -> Option<usize> {
    let has_content = kind != LiveChange::Removal;
    let find = |gives_way: fn(&Turn) -> bool| turns.iter().position(gives_way);
    let mut found = find(Turn::is_free);
    if has_content {
        found = found.or_else(|| find(|turn| turn.holds_removal() && !turn.is_sure));
    }
    if has_content && is_sure {
        found = found
            .or_else(|| find(Turn::holds_removal))
            .or_else(|| find(Turn::is_in_doubt));
    }
    found
}

/// Gives the changes that wait the orders up to the last one, as they are in the page. `compare` tells
/// which of two places goes first there.
pub fn page_orders(
    turns: &[Turn; CAPACITY],
    last: u64,
    compare: impl Fn(Option<ObjectId>, Option<ObjectId>) -> Ordering,
) -> [u64; CAPACITY] {
    turns.map(|turn| {
        if turn.is_free() {
            return 0;
        }
        let later = turns.iter().filter(|other| {
            !other.is_free()
                && compare(turn.place, other.place)
                    .then(turn.order.cmp(&other.order))
                    .is_lt()
        });
        last.saturating_sub(later.count() as u64)
    })
}

/// Finds the next phrase in the order of the changes, whose questions may end in another one. An object
/// goes before what it has inside, which its own words may already have. `settled` tells if no more
/// changes are expected, and `holds` if its first object contains the second one.
#[must_use]
pub fn next_turn(
    turns: &[Turn],
    settled: bool,
    now: Instant,
    holds: impl Fn(ObjectId, ObjectId) -> bool,
) -> Option<usize> {
    let resolving = turns.iter().filter(|turn| turn.is_resolving());
    let earliest = resolving.map(|turn| turn.order).min();
    // A phrase that has waited long enough brings with it the ones that go before.
    let mut limits = turns.iter().filter_map(Turn::last_wait);
    let overdue = limits.any(|limit| limit <= now);
    let (order, part) = turns
        .iter()
        .filter_map(|turn| Some((turn.order, turn.said_part()?)))
        .min_by_key(|(order, _)| *order)?;
    let around = |object: Option<ObjectId>| object.is_some_and(|object| holds(object, part));
    let waits_for_outer = turns.iter().any(|turn| around(turn.asked_part()));
    let in_turn = settled && !waits_for_outer && earliest.is_none_or(|earliest| order < earliest);
    if !in_turn && !overdue {
        return None;
    }
    let outer = turns.iter().position(|turn| around(turn.said_part()));
    outer.or_else(|| {
        turns
            .iter()
            .position(|turn| turn.order == order && turn.said_part().is_some())
    })
}

#[cfg(test)]
#[path = "turns/test_suite.rs"]
mod test_suite;
