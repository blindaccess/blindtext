//! Which progress bar to ask next, and which of its values are said.
//!
//! This piece only decides. The questions to the application, the voice and the clock are of the caller.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use domain::{ObjectId, ProgressPercent};

/// How often the same bar is told while it advances.
const PROGRESS_INTERVAL: Duration = Duration::from_secs(10);
/// Least time between two phrases, whatever their bars.
const PHRASE_GAP: Duration = Duration::from_secs(2);
/// The wait for a question that does not fit among those in flight.
const PAUSE_WITHOUT_ROOM: Duration = Duration::from_millis(50);
const RECENT_BARS: usize = 16;

/// A value of a bar, and when it came.
#[derive(Clone, Copy, Debug)]
pub struct ProgressValue {
    pub object: ObjectId,
    pub percent: ProgressPercent,
    pub time: Instant,
}

/// The bars that changed and have not been asked, and what was said of the recent ones.
pub struct ProgressWatch {
    queued: Vec<ObjectId>,
    /// A question had no room, so the next one waits until then.
    ask_at: Option<Instant>,
    /// What was last said of each recent bar.
    recent: [Option<ProgressValue>; RECENT_BARS],
    /// The bars that ended too close to another phrase, to be asked again one by one.
    ended: VecDeque<ObjectId>,
}

impl Default for ProgressWatch {
    // Reserve the memory before the first bar.
    fn default() -> Self {
        Self {
            queued: Vec::with_capacity(RECENT_BARS),
            ask_at: None,
            recent: [None; RECENT_BARS],
            ended: VecDeque::with_capacity(RECENT_BARS),
        }
    }
}

impl ProgressWatch {
    /// Leaves a bar that changed to be asked, once and within the reserved memory.
    pub fn enqueue(&mut self, object: ObjectId) {
        if self.queued.len() < RECENT_BARS && !self.queued.contains(&object) {
            self.queued.push(object);
        }
    }

    /// Keeps a bar whose question had no room. It may be its last change.
    pub fn ask_later(&mut self, object: ObjectId, now: Instant) {
        self.enqueue(object);
        self.ask_at = Some(now + PAUSE_WITHOUT_ROOM);
    }

    /// Takes the next bar to ask, or the one whose end is still to be told.
    pub fn next_bar(&mut self, now: Instant) -> Option<ObjectId> {
        if self.ask_at.is_some_and(|when| now < when) {
            return None;
        }
        self.ask_at = None;
        if !self.queued.is_empty() {
            return Some(self.queued.remove(0));
        }
        if self.is_close(now) {
            return None;
        }
        self.ended.pop_front()
    }

    /// Decides if a value is said, and remembers it if so.
    pub fn admit(&mut self, value: ProgressValue) -> bool {
        let mut same = self.recent.iter().flatten();
        let last = same.find(|last| last.object == value.object);
        if last.is_some_and(|last| !is_worth_saying(*last, value)) {
            return false;
        }
        if self.is_close(value.time) {
            self.keep_end(value.object, value.percent);
            return false;
        }
        self.remember(value);
        true
    }

    /// The phrase had no place, not even to wait. The end is told later, and any other value has
    /// another one after it.
    pub fn put_off(&mut self, object: ObjectId, percent: ProgressPercent) {
        for slot in &mut self.recent {
            slot.take_if(|last| last.object == object);
        }
        self.keep_end(object, percent);
    }

    /// Forgets every bar, when nobody knows them any more. A pause for lack of room goes on.
    pub fn clear(&mut self) {
        self.queued.clear();
        self.recent.fill(None);
        self.ended.clear();
    }

    // Keep the bar if this is its end, to tell it later.
    fn keep_end(&mut self, object: ObjectId, percent: ProgressPercent) {
        if percent.value() == 100 && self.ended.len() < RECENT_BARS && !self.ended.contains(&object)
        {
            self.ended.push_back(object);
        }
    }

    // Tell if another progress phrase was said just before.
    fn is_close(&self, now: Instant) -> bool {
        let phrases = self.recent.iter().flatten();
        phrases
            .map(|last| last.time)
            .max()
            .is_some_and(|last| now.duration_since(last) < PHRASE_GAP)
    }

    // Replace the same bar, a free place or the bar said longest ago.
    fn remember(&mut self, value: ProgressValue) {
        let slot = self.recent.iter_mut().min_by_key(|slot| match slot {
            Some(last) if last.object == value.object => (0, None),
            None => (1, None),
            Some(last) => (2, Some(last.time)),
        });
        if let Some(slot) = slot {
            *slot = Some(value);
        }
    }
}

// The end is told at once. Any other change waits, also the restart of a finished bar.
fn is_worth_saying(previous: ProgressValue, value: ProgressValue) -> bool {
    let from = previous.percent.value();
    let to = value.percent.value();
    from != to && (to == 100 || value.time.duration_since(previous.time) >= PROGRESS_INTERVAL)
}

#[cfg(test)]
#[path = "progress_watch/test_suite.rs"]
mod test_suite;
