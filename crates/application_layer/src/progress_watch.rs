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
/// How many times the end of a bar is asked.
const MOST_QUESTIONS: u8 = 3;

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
    /// The last question was about a change, so an end that waits goes now.
    is_turn_of_end: bool,
    /// The end that is being asked, and how many times its answer did not come.
    asked_end: Option<(ObjectId, u8)>,
    /// The last bar that was given is the one of that end, and not one that changed.
    is_asking_end: bool,
}

impl Default for ProgressWatch {
    // Reserve the memory before the first bar.
    fn default() -> Self {
        Self {
            queued: Vec::with_capacity(RECENT_BARS),
            ask_at: None,
            recent: [None; RECENT_BARS],
            ended: VecDeque::with_capacity(RECENT_BARS),
            is_turn_of_end: false,
            asked_end: None,
            is_asking_end: false,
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

    /// Keeps a bar whose question had no room. It may be its last change, and an end goes back to its own
    /// place, whatever the changes that wait are.
    pub fn ask_later(&mut self, object: ObjectId, now: Instant) {
        if self.asks_end_of(object) {
            self.ended.push_front(object);
            self.is_turn_of_end = true;
        } else {
            self.enqueue(object);
        }
        self.ask_at = Some(now + PAUSE_WITHOUT_ROOM);
    }

    /// Takes the next bar to ask, or the one whose end is still to be told. They take turns, because a
    /// bar that never stops changing would hold the end of the others.
    pub fn next_bar(&mut self, now: Instant) -> Option<ObjectId> {
        if self.ask_at.is_some_and(|when| now < when) {
            return None;
        }
        self.ask_at = None;
        self.is_asking_end = false;
        let can_end = !self.is_close(now) && !self.ended.is_empty();
        if self.queued.is_empty() || can_end && self.is_turn_of_end {
            self.is_turn_of_end = false;
            let end = can_end.then(|| self.ended.pop_front()).flatten();
            let before = self.asked_end.take().filter(|(bar, _)| Some(*bar) == end);
            self.asked_end = before.or(end.map(|bar| (bar, 0)));
            self.is_asking_end = end.is_some();
            return end;
        }
        self.is_turn_of_end = true;
        Some(self.queued.remove(0))
    }

    /// The answer about a bar did not come. Its end is asked again some times, because the bar does not
    /// change any more.
    pub fn note_unanswered(&mut self, object: ObjectId, now: Instant) {
        if !self.asks_end_of(object) {
            return;
        }
        let Some((_, times)) = self.asked_end.as_mut() else {
            return;
        };
        *times += 1;
        if *times < MOST_QUESTIONS {
            self.ended.push_front(object);
            self.ask_at = Some(now + PAUSE_WITHOUT_ROOM);
        }
    }

    // Tell whether the question on its way is about the end of this bar.
    fn asks_end_of(&self, object: ObjectId) -> bool {
        self.is_asking_end && self.asked_end.is_some_and(|(bar, _)| bar == object)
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
        self.asked_end = None;
        self.is_asking_end = false;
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
