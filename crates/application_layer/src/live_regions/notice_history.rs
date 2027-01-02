//! What the live regions said last, to say it only once and to read it again.

use std::time::{Duration, Instant};

use domain::{LiveRegionNavigation, ObjectId};

use super::Expansion;
use crate::waiting_speech::NoticeText;

const HISTORY_LENGTH: usize = 9;
const DUPLICATE_INTERVAL: Duration = Duration::from_millis(500);

/// A phrase of a live region.
#[derive(Clone, Debug)]
pub struct Notice {
    /// The object that reported the change.
    pub object: ObjectId,
    /// The object that has these words.
    pub part: ObjectId,
    pub text: NoticeText,
    /// The objects inside the part whose words are among these.
    pub expansion: Option<Expansion>,
    pub when: Instant,
    pub key: Option<u32>,
}

impl Notice {
    /// The words that can still be said. The ones of an object that may be secret now are left out, and
    /// with them the whole notice if they are its own.
    #[must_use]
    pub fn public_words(&self, is_public: impl Fn(ObjectId) -> bool) -> Option<&NoticeText> {
        if !is_public(self.object) || !is_public(self.part) {
            return None;
        }
        let Some(expansion) = &self.expansion else {
            return Some(&self.text);
        };
        if expansion
            .objects
            .iter()
            .flatten()
            .all(|&object| is_public(object))
        {
            return Some(&self.text);
        }
        (!expansion.own.is_empty()).then_some(&expansion.own)
    }
}

/// The last notices, from the newest, and the one that the user read.
#[derive(Default)]
pub struct NoticeHistory {
    notices: [Option<Notice>; HISTORY_LENGTH],
    cursor: usize,
    /// What the last notice took the place of: the oldest one, and the place of the user.
    replaced: (Option<Notice>, usize),
}

impl NoticeHistory {
    /// Tells whether a status or a marker of an editor repeats a status of the same key. `is_status` tells
    /// if an object is one of them.
    #[must_use]
    pub fn repeats_status(
        &self,
        notice: &Notice,
        is_marker: bool,
        is_status: impl Fn(ObjectId) -> bool,
    ) -> bool {
        let words = notice.text.as_str().trim();
        (is_marker || is_status(notice.object))
            && self.recent(notice.when).any(|previous| {
                previous.key == notice.key
                    && is_status(previous.object)
                    && (previous.text == notice.text
                        || (is_marker && previous.text.as_str().contains(words)))
            })
    }

    /// Rejects what the same source or an object around it has just said. `holds` tells if its first
    /// object contains the second one.
    pub fn remember(&mut self, notice: Notice, holds: impl Fn(ObjectId, ObjectId) -> bool) -> bool {
        self.keep_new(notice, |_| true, holds)
    }

    /// The same for the status of an editor. Another key that finds the same mistake has its own answer.
    pub fn remember_status(
        &mut self,
        notice: Notice,
        holds: impl Fn(ObjectId, ObjectId) -> bool,
    ) -> bool {
        let key = notice.key;
        self.keep_new(notice, |previous| previous.key == key, holds)
    }

    // Note what nobody has just said, among the notices that count.
    fn keep_new(
        &mut self,
        notice: Notice,
        counts: impl Fn(&Notice) -> bool,
        holds: impl Fn(ObjectId, ObjectId) -> bool,
    ) -> bool {
        let text = notice.text.as_str().trim();
        let is_told = |previous: &Notice| {
            let said = previous.text.as_str().trim();
            let is_around =
                holds(previous.object, notice.object) || holds(previous.part, notice.part);
            // two children that were added to the same object are two messages
            let is_same_part = previous.part == notice.part
                || holds(previous.part, notice.part)
                || holds(notice.part, previous.part);
            let is_same = previous.object == notice.object && is_same_part
                || holds(notice.object, previous.object);
            is_around && said.contains(text) || is_same && said == text
        };
        let is_repeated = self
            .recent(notice.when)
            .any(|previous| counts(previous) && is_told(previous));
        if is_repeated {
            return false;
        }
        self.notices.rotate_right(1);
        self.replaced = (self.notices[0].replace(notice), self.cursor);
        self.cursor = 0;
        true
    }

    /// Leaves the history as it was before the last notice.
    pub fn forget_last(&mut self) {
        self.notices[0] = self.replaced.0.take();
        self.notices.rotate_left(1);
        self.cursor = self.replaced.1;
    }

    /// Goes through the notices from the newest.
    pub fn read(&mut self, movement: LiveRegionNavigation) -> Option<&Notice> {
        let index = match movement {
            LiveRegionNavigation::Previous => self.cursor.saturating_add(1),
            LiveRegionNavigation::Next => self.cursor.checked_sub(1)?,
            LiveRegionNavigation::Last => 0,
        };
        let notice = self.notices.get(index)?.as_ref()?;
        self.cursor = index;
        Some(notice)
    }

    /// Erases every notice.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    // The notices so close to a moment that the next one may repeat them.
    fn recent(&self, when: Instant) -> impl Iterator<Item = &Notice> {
        let notices = self.notices.iter().flatten();
        notices.filter(move |previous| {
            when.saturating_duration_since(previous.when) <= DUPLICATE_INTERVAL
        })
    }
}

#[cfg(test)]
#[path = "notice_history/test_suite.rs"]
mod test_suite;
