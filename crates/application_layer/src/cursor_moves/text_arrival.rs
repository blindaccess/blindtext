//! The cursor that goes to another paragraph.
//!
//! Writer gives an object of its own to each paragraph, also to the ones in the cells of a table, and
//! the focus goes there with the cursor. For the user it is one text, so the answer is the text of
//! the new place and not the role of the object.

use std::time::{Duration, Instant};

use domain::{ObjectId, TextGranularity};

use super::{CursorMovement, CursorMoves};
use crate::navigation_keys::{Navigation, NavigationKeys};

/// How long the cursor may come after the focus. Then the application is asked where it is.
const CURSOR_DELAY: Duration = Duration::from_millis(100);

/// What is known of the cursor that comes with a focus.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Arrival {
    #[default]
    None,
    /// The focus went to an object that is not known yet.
    Unknown,
    /// It is a paragraph, whose first place has not been read.
    Here(Instant),
}

/// What was said just before a text, which goes after it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Context {
    #[default]
    None,
    /// The way to the new paragraph.
    Way,
    /// The answer of «where am I», which any key leaves behind.
    Answer,
}

/// The paragraph of the last focus, and whether the cursor has just come to it.
#[derive(Debug, Default)]
pub struct TextArrival {
    /// The window whose text had the focus.
    window: Option<ObjectId>,
    arrival: Arrival,
    context: Context,
}

/// The keys that wait for their movement, kept while the focus goes to a paragraph.
#[derive(Debug)]
pub struct KeptKeys {
    keys: NavigationKeys,
    /// The new object is already known to be a paragraph.
    is_known: bool,
    /// An arrow brought the cursor, or it comes from another paragraph of the same text.
    same_text: bool,
}

impl KeptKeys {
    /// Tells whether the user goes on in the text that he was in.
    #[must_use]
    pub const fn same_text(&self) -> bool {
        self.same_text
    }
}

impl TextArrival {
    /// Another focus comes, and the first place of this one is no longer waited for.
    pub const fn leave(&mut self) {
        self.arrival = Arrival::None;
        self.context = Context::None;
    }

    /// Before a focus that is or may be a paragraph, takes the keys that wait for the cursor. Without
    /// an answer, nobody knows yet whether it is one.
    pub fn keep_keys(
        &mut self,
        moves: &mut CursorMoves,
        (is_paragraph, window): (Option<bool>, Option<ObjectId>),
        now_ns: u64,
    ) -> Option<KeptKeys> {
        if is_paragraph == Some(false) {
            self.window = None;
            return None;
        }
        let is_known = is_paragraph.is_some();
        let same_text = is_known && self.moved_inside(moves, window, now_ns);
        Some(KeptKeys {
            keys: std::mem::take(&mut moves.keys),
            is_known,
            same_text,
        })
    }

    /// The focus is in the paragraph, whose first place will be read after what was said of the way.
    pub const fn enter(
        &mut self,
        moves: &mut CursorMoves,
        kept: KeptKeys,
        is_silent: bool,
        now: Instant,
    ) {
        moves.keys = kept.keys;
        // The same column of another paragraph has not been read.
        moves.keys.forget_offset();
        self.context = if kept.is_known && !(kept.same_text && is_silent) {
            Context::Way
        } else {
            Context::None
        };
        self.arrival = if kept.is_known {
            Arrival::Here(now)
        } else {
            Arrival::Unknown
        };
    }

    /// The object of the focus is known by now, with its window if it is a paragraph. Tells whether its
    /// text is read without its role.
    pub fn meet(
        &mut self,
        moves: &mut CursorMoves,
        (is_paragraph, window): (bool, Option<ObjectId>),
        (now, now_ns): (Instant, u64),
    ) -> bool {
        let same_text = self.moved_inside(moves, window, now_ns);
        if self.arrival != Arrival::Unknown {
            return false;
        }
        if !is_paragraph {
            self.leave();
            moves.keys.clear();
            return false;
        }
        self.arrival = Arrival::Here(now);
        self.context = if same_text {
            Context::None
        } else {
            Context::Way
        };
        same_text
    }

    // Tell whether the cursor moved inside one text, also when an arrow brought it, and note the window
    // of its new paragraph.
    fn moved_inside(
        &mut self,
        moves: &mut CursorMoves,
        window: Option<ObjectId>,
        now_ns: u64,
    ) -> bool {
        let before = std::mem::replace(&mut self.window, window);
        // no arrow goes from the text of a window to the one of another, so it asked nothing of this one
        if window.is_some() && before.is_some() && before != window {
            moves.keys.clear();
        }
        window.is_some() && (before == window || moves.keys.waits(now_ns))
    }

    /// Takes the place of now when the application did not tell the one of a new paragraph.
    pub fn look_for(&self, moves: &mut CursorMoves, here: CursorMovement) {
        if moves.pending.is_none() && self.is_overdue(here.hour) {
            moves.pending = Some(here);
        }
    }

    // Tell whether the cursor of this paragraph did not come.
    fn is_overdue(&self, now: Instant) -> bool {
        matches!(self.arrival, Arrival::Here(since) if now.duration_since(since) > CURSOR_DELAY)
    }

    // The first place is read whole when no arrow asked for less, as after Tab or Enter.
    pub(super) fn take_arrival(
        &mut self,
        navigation: Option<Navigation>,
        arrival_ns: u64,
    ) -> Option<Navigation> {
        let arrival = std::mem::take(&mut self.arrival);
        navigation.or_else(|| {
            (arrival != Arrival::None).then_some(Navigation {
                arrival_ns,
                granularity: TextGranularity::Line,
                selection: false,
            })
        })
    }

    // Tell whether the first place of a text has not been read.
    pub(super) fn is_awaited(&self) -> bool {
        self.arrival != Arrival::None
    }

    /// The text that was asked goes after the answer of «where am I».
    pub const fn follow_answer(&mut self) {
        self.context = Context::Answer;
    }

    /// A new key does not want the line of «where am I». Tells whether nothing else is on its way.
    pub fn leave_answer(&mut self, moves: &CursorMoves) -> bool {
        self.context == Context::Answer
            && self.take_context()
            && moves.pending.is_none()
            && moves.next.is_none()
    }

    /// Tells whether the text goes after what was said before. It does only once.
    pub fn take_context(&mut self) -> bool {
        std::mem::take(&mut self.context) != Context::None
    }

    /// Tells whether what goes before the text is still being said.
    #[must_use]
    pub fn has_context(&self) -> bool {
        self.context != Context::None
    }

    /// Tells whether nothing can be read of the focus because nobody knows what it is.
    #[must_use]
    pub fn is_unknown(&self) -> bool {
        self.arrival == Arrival::Unknown
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    const KEY_RIGHT: u32 = 0xFF53;
    const TIME_NS: u64 = 1_000_000_000;

    // Give the arrow that waits, as the application answers it.
    fn arrow() -> Option<Navigation> {
        let mut keys = NavigationKeys::default();
        assert!(keys.press(KEY_RIGHT, 0, TIME_NS));
        keys.take(TIME_NS, 0, false)
    }

    fn arrived() -> TextArrival {
        arrived_at(Instant::now())
    }

    fn arrived_at(now: Instant) -> TextArrival {
        TextArrival {
            arrival: Arrival::Here(now),
            ..TextArrival::default()
        }
    }

    // Tab and Enter ask for no unit, and an arrow asks for its own.
    #[test]
    fn a_new_paragraph_is_read_whole_unless_an_arrow_asks_for_less() {
        let line = arrived().take_arrival(None, TIME_NS).unwrap();
        assert_eq!(line.granularity, TextGranularity::Line);
        let letter = arrived().take_arrival(arrow(), TIME_NS).unwrap();
        assert_eq!(letter.granularity, TextGranularity::Character);
    }

    // Later movements without a key are of the program.
    #[test]
    fn only_the_first_place_is_read_without_an_arrow() {
        let mut next = arrived();
        assert!(next.take_arrival(None, TIME_NS).is_some());
        assert!(next.take_arrival(None, TIME_NS).is_none());
        let mut left = arrived();
        left.leave();
        assert!(left.take_arrival(None, TIME_NS).is_none());
    }

    // The application is asked for a cursor that does not come.
    #[test]
    fn a_paragraph_does_not_wait_for_ever_for_its_cursor() {
        // every time is counted from the same one, however slow the computer of the test is
        let now = Instant::now();
        let mut next = arrived_at(now);
        assert!(!next.is_overdue(now) && !next.is_overdue(now + CURSOR_DELAY));
        assert!(next.is_overdue(now + CURSOR_DELAY + Duration::from_nanos(1)));
        next.take_arrival(None, TIME_NS);
        assert!(!next.is_overdue(now + CURSOR_DELAY * 2));
    }

    #[test]
    fn the_text_goes_after_the_context_only_once() {
        for context in [Context::Way, Context::Answer] {
            let mut next = TextArrival {
                context,
                ..arrived()
            };
            assert!(next.take_context());
            assert!(!next.take_context());
        }
    }

    // The way to a paragraph is still heard before its text when another key comes.
    #[test]
    fn a_key_only_leaves_the_line_of_an_answer() {
        for (context, is_left) in [
            (Context::None, false),
            (Context::Way, false),
            (Context::Answer, true),
        ] {
            let mut next = TextArrival {
                context,
                ..arrived()
            };
            assert_eq!(
                next.leave_answer(&CursorMoves::default()),
                is_left,
                "{context:?}"
            );
            assert_eq!(next.take_context(), context == Context::Way, "{context:?}");
        }
    }
}
