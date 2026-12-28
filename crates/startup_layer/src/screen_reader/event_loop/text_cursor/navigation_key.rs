//! The navigation key behind each movement of the cursor.
//!
//! An application may take seconds to move the cursor, and one key may move it several times: the
//! application repeats a held key by itself, or passes through other places before the last one.
//! The reader has to say where the cursor stays, so a key owns the movements that follow it
//! closely. Any other key ends the wait. A terminal also moves its cursor by itself while its
//! program draws, so there each key owns one movement and what comes at once with it, or all of
//! them while it is held.

use infrastructure_atspi::service::TextGranularity;

use super::{MASK_CONTROL, MASK_SHIFT};

/// How long an application may take to move the cursor after a key.
const FIRST_MOVEMENT_NS: u64 = 5_000_000_000;
/// How long it may take between two movements of the same key.
const NEXT_MOVEMENT_NS: u64 = 1_000_000_000;
/// How long the cursor of a terminal may take to settle after its first movement.
const SETTLE_NS: u64 = 60_000_000;
/// How long before the notice of its key a movement may arrive.
const LEAD_NS: u64 = 20_000_000;
/// How long a key is pressed before an application may repeat it.
const REPEAT_NS: u64 = 200_000_000;
/// How long a key is followed without its release, which may have been lost.
const LONGEST_HOLD_NS: u64 = 20_000_000_000;

/// Keysyms of the navigation keys.
const KEY_START: u32 = 0xFF50;
const KEY_LEFT: u32 = 0xFF51;
const KEY_UP: u32 = 0xFF52;
const KEY_RIGHT: u32 = 0xFF53;
const KEY_DOWN: u32 = 0xFF54;
const KEY_PROGRESS: u32 = 0xFF55;
const KEY_BACKSPACE: u32 = 0xFF56;
const KEY_END: u32 = 0xFF57;
/// The same keys, in the same order, on a keypad without Num Lock.
const KEYPAD_START: u32 = 0xFF95;
const KEYPAD_END: u32 = 0xFF9C;

/// What a navigation key asks to read.
#[derive(Clone, Copy, Debug)]
pub(super) struct Navigation {
    pub(super) arrival_ns: u64,
    pub(super) granularity: TextGranularity,
    pub(super) selection: bool,
}

/// The last navigation key and the movements that it still owns.
#[derive(Default)]
pub(super) struct NavigationKeys {
    last: Option<Navigation>,
    /// Keys that no movement has answered yet.
    unanswered: u32,
    held_symbol: Option<u32>,
    from_ns: u64,
    until_ns: u64,
    limit_ns: u64,
    read_offset: Option<i32>,
}

impl NavigationKeys {
    // Wait for the movements of a navigation key. After any other key, wait for none.
    pub(super) fn press(&mut self, symbol: u32, current_status: u32, arrival_ns: u64) -> bool {
        let Some(granularity) = granularity_of(symbol, current_status & MASK_CONTROL != 0) else {
            self.clear();
            return false;
        };
        // The movement of the previous key may still be on its way.
        let expired = arrival_ns > self.until_ns;
        if expired || self.last.is_none() || self.read_offset.is_some() {
            self.from_ns = arrival_ns.saturating_sub(LEAD_NS);
        }
        self.unanswered = if expired { 1 } else { self.unanswered + 1 };
        self.held_symbol = Some(symbol);
        self.read_offset = None;
        self.limit_ns = arrival_ns.saturating_add(FIRST_MOVEMENT_NS);
        self.until_ns = self.limit_ns;
        self.last = Some(Navigation {
            arrival_ns,
            granularity,
            selection: current_status & MASK_SHIFT != 0,
        });
        true
    }

    // Wait only for the last repetitions of a held key.
    pub(super) fn release(&mut self, symbol: u32, time_ns: u64) {
        if self.held_symbol != Some(symbol) {
            return;
        }
        if self.repeats(time_ns) {
            let last_ns = time_ns.saturating_add(NEXT_MOVEMENT_NS);
            self.until_ns = self.until_ns.max(last_ns);
        }
        self.held_symbol = None;
        self.limit_ns = time_ns.saturating_add(FIRST_MOVEMENT_NS);
    }

    // Whether the last key is pressed for long enough to repeat.
    fn repeats(&self, time_ns: u64) -> bool {
        self.held_symbol.is_some()
            && self.last.is_some_and(|navigation| {
                time_ns.saturating_sub(navigation.arrival_ns) >= REPEAT_NS
            })
    }

    // Whether the last key is down, and not for so long that its release was lost.
    fn is_followed(&self, time_ns: u64) -> bool {
        self.held_symbol.is_some()
            && self.last.is_some_and(|navigation| {
                time_ns.saturating_sub(navigation.arrival_ns) <= LONGEST_HOLD_NS
            })
    }

    // Return the key behind a movement to a place that it has not read yet.
    pub(super) fn take(
        &mut self,
        received_ns: u64,
        offset: i32,
        terminal: bool,
    ) -> Option<Navigation> {
        let held = self.is_followed(received_ns) && (!terminal || self.repeats(received_ns));
        let in_time = received_ns >= self.from_ns && (held || received_ns <= self.until_ns);
        let navigation = self
            .last
            .filter(|_| in_time && self.read_offset != Some(offset))?;
        self.read_offset = Some(offset);
        self.answer(received_ns, held, terminal);
        Some(navigation)
    }

    // Count a movement, and leave the time that the next one may take.
    fn answer(&mut self, received_ns: u64, held: bool, terminal: bool) {
        let last_answer = self.unanswered == 1;
        self.unanswered = self.unanswered.saturating_sub(1);
        let limit_ns = if held { u64::MAX } else { self.limit_ns };
        // While another key waits for its movement, the time of that key still counts.
        if terminal && (held || last_answer) {
            self.until_ns = received_ns.saturating_add(SETTLE_NS);
        } else if !terminal && self.unanswered == 0 {
            self.until_ns = received_ns.saturating_add(NEXT_MOVEMENT_NS).min(limit_ns);
        }
    }

    // Take any place as new, because the cursor is in another text now.
    pub(super) const fn forget_offset(&mut self) {
        self.read_offset = None;
    }

    // Tell whether an arrow has not had its movement yet.
    pub(super) fn waits(&self, now_ns: u64) -> bool {
        self.last.is_some() && self.read_offset.is_none() && now_ns <= self.until_ns
    }

    // Forget the keys of the previous focus.
    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }
}

/// The granularity a navigation key asks for; `None` if the key does not navigate.
#[must_use]
fn granularity_of(symbol: u32, control: bool) -> Option<TextGranularity> {
    let symbol = match symbol {
        KEYPAD_START..=KEYPAD_END => symbol - KEYPAD_START + KEY_START,
        _ => symbol,
    };
    match symbol {
        KEY_UP | KEY_DOWN | KEY_PROGRESS | KEY_BACKSPACE => Some(TextGranularity::Line),
        KEY_START | KEY_END if control => Some(TextGranularity::Line),
        KEY_LEFT | KEY_RIGHT if control => Some(TextGranularity::Word),
        KEY_START | KEY_END | KEY_LEFT | KEY_RIGHT => Some(TextGranularity::Character),
        _ => None,
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    const MILLISECOND: u64 = 1_000_000;

    // Press and release Down at the given milliseconds.
    fn tapped_down(times_ms: &[u64]) -> NavigationKeys {
        let mut keys = NavigationKeys::default();
        for time in times_ms {
            assert!(keys.press(KEY_DOWN, 0, time * MILLISECOND));
            keys.release(KEY_DOWN, (time + 15) * MILLISECOND);
        }
        keys
    }

    // Tell whether the movement at a millisecond is read.
    fn reads(keys: &mut NavigationKeys, time_ms: u64, offset: i32) -> bool {
        keys.take(time_ms * MILLISECOND, offset, false).is_some()
    }

    // The same, for a terminal.
    fn terminal_reads(keys: &mut NavigationKeys, time_ms: u64, offset: i32) -> bool {
        keys.take(time_ms * MILLISECOND, offset, true).is_some()
    }

    #[test]
    fn slow_application_still_answers_the_key() {
        assert!(reads(&mut tapped_down(&[100]), 100, 7));
        assert!(reads(&mut tapped_down(&[100]), 5_100, 7));
        assert!(!reads(&mut tapped_down(&[100]), 5_116, 7));
    }

    #[test]
    fn an_arrow_waits_until_its_movement_or_its_time() {
        let mut keys = tapped_down(&[100]);
        assert!(keys.waits(200 * MILLISECOND));
        assert!(!keys.waits(9_000 * MILLISECOND));
        assert!(reads(&mut keys, 105, 900));
        assert!(!keys.waits(200 * MILLISECOND));
        assert!(!NavigationKeys::default().waits(0));
    }

    // The last place is where the cursor stays, and the same place is read once.
    #[test]
    fn key_reads_each_new_place_of_its_cursor() {
        let mut keys = tapped_down(&[100]);
        assert!(reads(&mut keys, 105, 900));
        assert!(!reads(&mut keys, 106, 900));
        assert!(reads(&mut keys, 107, 20));
        assert!(!reads(&mut keys, 1_108, 40));
    }

    #[test]
    fn slow_burst_is_read_until_its_end() {
        let mut keys = tapped_down(&[100, 133, 166, 199]);
        for (step, time) in [300, 900, 1_500, 2_100].into_iter().enumerate() {
            assert!(reads(&mut keys, time, i32::try_from(step).unwrap()));
        }
    }

    // The second movement of two quick keys may take longer than what follows a last one.
    #[test]
    fn each_key_of_a_burst_keeps_its_own_time() {
        let mut keys = tapped_down(&[100, 133]);
        assert!(reads(&mut keys, 300, 1));
        assert!(reads(&mut keys, 1_500, 2));
        // both keys have their answer, so only what comes at once is still theirs
        assert!(!reads(&mut keys, 2_501, 3));
        // one movement for both keys does not extend their time
        let mut keys = tapped_down(&[100, 133]);
        assert!(reads(&mut keys, 300, 2));
        assert!(!reads(&mut keys, 5_149, 3));
    }

    // The application repeats a held key, and the next paragraph has the cursor in the same column.
    #[test]
    fn the_same_column_of_another_text_is_read() {
        let mut keys = NavigationKeys::default();
        keys.press(KEY_DOWN, 0, 100 * MILLISECOND);
        assert!(reads(&mut keys, 110, 3));
        assert!(!reads(&mut keys, 500, 3));
        keys.forget_offset();
        assert!(reads(&mut keys, 533, 3));
        assert!(!reads(&mut keys, 534, 3));
    }

    // A program that moves its cursor without end is not followed for ever.
    #[test]
    fn movements_without_a_key_end() {
        let mut keys = tapped_down(&[100]);
        let read = (0..100)
            .filter(|step| reads(&mut keys, 200 + 100 * step, i32::try_from(*step).unwrap()))
            .count();
        assert_eq!(read, 50);
    }

    // A program that draws ten times a second must not repeat the line after each key.
    #[test]
    fn terminal_key_owns_what_comes_at_once() {
        for released_ms in [115, 180] {
            let mut keys = NavigationKeys::default();
            keys.press(KEY_DOWN, 0, 100 * MILLISECOND);
            assert!(terminal_reads(&mut keys, 110, 1));
            keys.release(KEY_DOWN, released_ms * MILLISECOND);
            assert!(terminal_reads(&mut keys, 150, 2));
            assert!(terminal_reads(&mut keys, 170, 3));
            assert!(!terminal_reads(&mut keys, 171, 4));
            assert!(!terminal_reads(&mut keys, 250, 5));
        }
        assert!(terminal_reads(&mut tapped_down(&[100]), 5_100, 1));
    }

    #[test]
    fn slow_burst_in_a_terminal_is_read_until_its_end() {
        let mut keys = tapped_down(&[100, 133, 166]);
        assert!(terminal_reads(&mut keys, 700, 1));
        assert!(terminal_reads(&mut keys, 1_300, 2));
        assert!(terminal_reads(&mut keys, 1_900, 3));
        assert!(!terminal_reads(&mut keys, 2_000, 4));
    }

    #[test]
    fn key_held_in_a_terminal_is_read_until_its_release() {
        let mut keys = NavigationKeys::default();
        keys.press(KEY_UP, 0, 100 * MILLISECOND);
        for (step, time) in [110, 600, 633, 666].into_iter().enumerate() {
            assert!(terminal_reads(
                &mut keys,
                time,
                i32::try_from(step).unwrap()
            ));
        }
        keys.release(KEY_UP, 670 * MILLISECOND);
        assert!(terminal_reads(&mut keys, 1_600, 10));
        assert!(!terminal_reads(&mut keys, 1_671, 11));
    }

    #[test]
    fn held_key_is_read_until_its_release() {
        let mut keys = NavigationKeys::default();
        keys.press(KEY_DOWN, 0, 100 * MILLISECOND);
        for step in 0..300 {
            assert!(reads(
                &mut keys,
                500 + 33 * step,
                i32::try_from(step).unwrap()
            ));
        }
        keys.release(KEY_UP, 10_400 * MILLISECOND);
        keys.release(KEY_DOWN, 10_400 * MILLISECOND);
        assert!(reads(&mut keys, 10_450, 1_000));
        assert!(!reads(&mut keys, 11_451, 1_001));
    }

    // A release that was lost does not leave the cursor followed for ever.
    #[test]
    fn a_key_without_its_release_is_left_after_a_while() {
        for terminal in [false, true] {
            let mut keys = NavigationKeys::default();
            keys.press(KEY_DOWN, 0, 100 * MILLISECOND);
            let mut read =
                |time_ms: u64, offset| keys.take(time_ms * MILLISECOND, offset, terminal).is_some();
            assert!(read(110, 1));
            assert!(read(10_000, 2), "{terminal}");
            assert!(!read(30_000, 3), "{terminal}");
        }
    }

    #[test]
    fn movement_may_arrive_just_before_its_key() {
        assert!(reads(&mut tapped_down(&[100]), 80, 7));
        assert!(!reads(&mut tapped_down(&[100]), 79, 7));
        // The key before is still waiting, so the movement can be its own.
        assert!(reads(&mut tapped_down(&[100, 200]), 150, 7));
    }

    #[test]
    fn another_key_ends_the_wait() {
        let mut keys = tapped_down(&[100]);
        assert!(!keys.press(0x61, 0, 110 * MILLISECOND));
        assert!(!reads(&mut keys, 120, 7));
    }

    #[test]
    fn shift_marks_a_selection() {
        let mut keys = NavigationKeys::default();
        keys.press(KEY_RIGHT, MASK_SHIFT, 0);
        let navigation = keys.take(MILLISECOND, 7, false).unwrap();
        assert!(navigation.selection);
        assert_eq!(navigation.granularity, TextGranularity::Character);
    }

    #[test]
    fn vertical_arrows_and_page_keys_request_line_navigation() {
        for symbol in [
            0xFF52, 0xFF54, 0xFF55, 0xFF56, 0xFF97, 0xFF99, 0xFF9A, 0xFF9B,
        ] {
            assert_eq!(granularity_of(symbol, false), Some(TextGranularity::Line));
        }
    }

    #[test]
    fn start_and_end_request_line_with_control_but_character_alone() {
        for symbol in [0xFF50, 0xFF57, 0xFF95, 0xFF9C] {
            assert_eq!(granularity_of(symbol, true), Some(TextGranularity::Line));
            assert_eq!(
                granularity_of(symbol, false),
                Some(TextGranularity::Character)
            );
        }
    }

    #[test]
    fn horizontal_arrows_request_word_with_control_and_character_without_it() {
        for symbol in [0xFF51, 0xFF53, 0xFF96, 0xFF98] {
            assert_eq!(granularity_of(symbol, true), Some(TextGranularity::Word));
            assert_eq!(
                granularity_of(symbol, false),
                Some(TextGranularity::Character)
            );
        }
    }

    #[test]
    fn nonnavigational_key_requests_nothing() {
        for symbol in [0x61, 0xFF09, 0xFF94, 0xFF9D] {
            assert_eq!(granularity_of(symbol, false), None);
        }
    }
}
