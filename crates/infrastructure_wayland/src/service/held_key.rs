//! Grabs the whole keyboard while a reader key is held, so its release is never lost.
//!
//! Mutter 48 keeps a grabbed modifier pressed forever if it is released after repeating, and
//! then no key reaches the applications (decision 0111).

use std::time::{Duration, Instant};

use application_layer::CutoffImmediate;

use super::navigation::monitor_failure;
use super::{EndWork, Resources};
use crate::ErrorMonitorKeyboard;
use crate::keyboard::EventKeyboard;

// The capture guard closes the connection after five seconds without a renewal.
const RENEWAL: Duration = Duration::from_secs(2);
// Give the keyboard back if the release never arrives, for example after unplugging it.
const LIMIT_WITHOUT_EVENTS: Duration = Duration::from_secs(60);

/// A press that comes later than this is not a repetition of the last one, whose release was lost.
const SAME_PRESS: Duration = Duration::from_secs(2);
/// Ordinary keys that are followed at once, more than anybody holds.
const ORDINARY_KEYS: usize = 16;

/// How the compositor grabs a reader key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum KindGrab {
    Modifier,
    Keystroke,
}

#[derive(Clone, Copy, Debug)]
struct Hold {
    press: EventKeyboard,
    kind: KindGrab,
    captures: bool,
    last_event: Instant,
    renewed: Instant,
}

/// The reader keys that are down, followed by key code because locks can change their symbols.
#[derive(Debug, Default)]
pub(super) struct HeldKey {
    reader: [Option<Hold>; 4],
    /// The other keys that are down, with their last event. One of them does not become a key of
    /// the reader while it repeats, even if a lock changes its symbol.
    ordinary: [Option<(u16, Instant)>; ORDINARY_KEYS],
}

impl HeldKey {
    // A keystroke captures at once; a modifier only needs it from its first repetition.
    pub(super) fn observe(&mut self, event: EventKeyboard, kind: Option<KindGrab>, now: Instant) {
        let is_same = |hold: &Hold| hold.press.source_code == event.source_code;
        let place = self
            .reader
            .iter_mut()
            .find(|hold| hold.as_ref().is_some_and(is_same));
        let is_down = event.pressed_key();
        if let Some(place) = place {
            // Another key says nothing of this one, whose release may be lost.
            place.take_if(|_| !is_down);
            if let Some(hold) = place {
                hold.last_event = now;
                hold.captures = true;
            }
        } else if !is_down {
            self.release_ordinary(event.source_code);
        } else if !self.repeats_ordinary(event.source_code, now) {
            match kind {
                Some(kind) => self.add(event, kind, now),
                None => self.add_ordinary(event.source_code, now),
            }
        }
    }

    // Tell whether an ordinary key that is down says that it goes on.
    fn repeats_ordinary(&mut self, code: u16, now: Instant) -> bool {
        let mut down = self.ordinary.iter_mut().flatten();
        let Some((_, last)) = down.find(|(held, _)| *held == code) else {
            return false;
        };
        let repeats = now.saturating_duration_since(*last) < SAME_PRESS;
        *last = now;
        if !repeats {
            self.release_ordinary(code);
        }
        repeats
    }

    // Follow one more ordinary key, in a free place or in the one that has been silent the longest.
    fn add_ordinary(&mut self, code: u16, now: Instant) {
        let oldest = |slot: &&mut Option<(u16, Instant)>| slot.map(|(_, last)| last);
        if let Some(slot) = self.ordinary.iter_mut().min_by_key(oldest) {
            *slot = Some((code, now));
        }
    }

    fn release_ordinary(&mut self, code: u16) {
        for slot in &mut self.ordinary {
            slot.take_if(|(held, _)| *held == code);
        }
    }

    // Follow one more reader key.
    fn add(&mut self, press: EventKeyboard, kind: KindGrab, now: Instant) {
        let free = self.reader.iter_mut().find(|hold| hold.is_none());
        if let Some(free) = free {
            *free = Some(Hold {
                press,
                kind,
                captures: kind == KindGrab::Keystroke,
                last_event: now,
                renewed: now,
            });
        }
    }

    fn holds(&self) -> impl Iterator<Item = &Hold> {
        self.reader.iter().flatten()
    }

    pub(super) fn is_down(&self) -> bool {
        self.holds().next().is_some()
    }

    pub(super) fn captures(&self) -> bool {
        self.holds().any(|hold| hold.captures)
    }

    // The grabbed modifier has to leave the table before its release.
    pub(super) fn removes_modifiers(&self) -> bool {
        self.holds()
            .any(|hold| hold.captures && hold.kind == KindGrab::Modifier)
    }

    // The release of a key that has said nothing for too long, for everybody who believes it down.
    pub(super) fn overdue(&self, now: Instant) -> Option<EventKeyboard> {
        let is_late =
            |hold: &&Hold| now.saturating_duration_since(hold.last_event) >= LIMIT_WITHOUT_EVENTS;
        let press = self.holds().find(is_late)?.press;
        Some(EventKeyboard {
            released_resource: true,
            ..press
        })
    }

    // Tell whether the capture needs a renewal.
    fn advance(&mut self, now: Instant) -> bool {
        let mut is_due = false;
        for hold in self
            .reader
            .iter_mut()
            .flatten()
            .filter(|hold| hold.captures)
        {
            if now.saturating_duration_since(hold.renewed) >= RENEWAL {
                hold.renewed = now;
                is_due = true;
            }
        }
        is_due
    }

    // When to look at them again: to renew the capture, or because a release is missing.
    fn deadline(&self) -> Option<Instant> {
        let overdue = |hold: &Hold| hold.last_event.checked_add(LIMIT_WITHOUT_EVENTS);
        let renewal = |hold: &Hold| hold.renewed.checked_add(RENEWAL).filter(|_| hold.captures);
        self.holds()
            .flat_map(|hold| [overdue(hold), renewal(hold)])
            .flatten()
            .min()
    }
}

impl<V: CutoffImmediate, A: CutoffImmediate> Resources<V, A> {
    // Follow a physical event and change the capture target when a hold starts or ends.
    pub(super) fn observe_hold(
        &mut self,
        event: EventKeyboard,
    ) -> Result<(), EndWork<V::Error, A::Error>> {
        let Some(grabs) = &mut self.navigation_grabs else {
            return Ok(());
        };
        let before = grabs.held.captures();
        let kind = grabs.kind_of(event.symbol);
        grabs.held.observe(event, kind, Instant::now());
        let captures = grabs.held.captures();
        if captures != before {
            self.monitor
                .schedule_capture_total(captures)
                .map_err(monitor_failure)?;
        }
        Ok(())
    }

    // Keep the capture alive while the key is down.
    pub(super) fn advance_hold(&mut self, now: Instant) -> Result<(), ErrorMonitorKeyboard> {
        let Some(grabs) = &mut self.navigation_grabs else {
            return Ok(());
        };
        let renewal = grabs.held.advance(now);
        let capture = self.monitor.state_control().capture;
        if renewal && capture.confirmed_item && capture.goal {
            self.monitor.renew_capture_total()?;
        }
        Ok(())
    }

    pub(super) fn deadline_hold(&self) -> Option<Instant> {
        self.navigation_grabs
            .as_ref()
            .and_then(|grabs| grabs.held.deadline())
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    fn event(source_code: u16, released_resource: bool) -> EventKeyboard {
        EventKeyboard {
            released_resource,
            current_status: 0,
            symbol: 0,
            unichar: 0,
            source_code,
        }
    }

    #[test]
    fn modifier_captures_from_its_first_repetition_until_its_release() {
        let now = Instant::now();
        let mut held = HeldKey::default();
        held.observe(event(118, false), Some(KindGrab::Modifier), now);
        assert!(!held.captures());
        // it is looked at again even if it never repeats and nobody types
        assert_eq!(held.deadline(), now.checked_add(LIMIT_WITHOUT_EVENTS));
        held.observe(event(118, false), Some(KindGrab::Modifier), now);
        assert!(held.captures() && held.removes_modifiers());
        held.observe(event(53, true), None, now);
        assert!(held.captures());
        held.observe(event(118, true), Some(KindGrab::Modifier), now);
        assert!(!held.captures() && !held.removes_modifiers());
    }

    #[test]
    fn keystroke_captures_at_once_and_ends_by_code_with_another_symbol() {
        let now = Instant::now();
        let mut held = HeldKey::default();
        held.observe(event(90, false), Some(KindGrab::Keystroke), now);
        assert!(held.captures() && !held.removes_modifiers());
        held.observe(event(90, true), None, now);
        assert!(!held.captures());
    }

    #[test]
    fn ordinary_keys_and_lone_releases_never_capture() {
        let now = Instant::now();
        let mut held = HeldKey::default();
        held.observe(event(53, false), None, now);
        held.observe(event(53, false), None, now);
        held.observe(event(90, true), Some(KindGrab::Keystroke), now);
        assert!(!held.captures() && held.deadline().is_none());
    }

    #[test]
    fn capture_is_renewed_and_a_lost_release_returns_the_keyboard() {
        let now = Instant::now();
        let mut held = HeldKey::default();
        held.observe(event(90, false), Some(KindGrab::Keystroke), now);
        assert_eq!(held.deadline(), now.checked_add(RENEWAL));
        assert!(!held.advance(now));
        assert!(held.advance(now + RENEWAL) && held.captures());
        // the letters that somebody types meanwhile do not hold the key
        let late = now + LIMIT_WITHOUT_EVENTS;
        let typed = now + RENEWAL * 2;
        held.observe(event(53, false), None, typed);
        assert!(held.overdue(typed).is_none());
        let release = held.overdue(late).unwrap();
        assert!(release.released_resource && release.source_code == 90);
        held.observe(release, Some(KindGrab::Keystroke), late);
        assert!(!held.captures() && held.overdue(late).is_none());
    }

    // Num Lock turns a held zero of the keypad into Insert, which is not a press of the reader key.
    #[test]
    fn an_ordinary_key_that_repeats_with_another_symbol_never_captures() {
        let keystroke = Some(KindGrab::Keystroke);
        let start = Instant::now();
        let after = |ms| start + Duration::from_millis(ms);
        let mut held = HeldKey::default();
        held.observe(event(90, false), None, start);
        // more keys than the ones that are followed come and go meanwhile
        for turn in 0..40 {
            held.observe(event(38, false), None, after(turn * 30));
            held.observe(event(38, true), None, after(turn * 30 + 10));
            held.observe(event(90, false), None, after(turn * 30 + 20));
        }
        held.observe(event(90, false), keystroke, after(1_300));
        assert!(!held.is_down() && !held.captures());
        held.observe(event(90, true), keystroke, after(1_400));
        held.observe(event(90, false), keystroke, after(1_500));
        assert!(held.captures());
        // a release that was lost does not disable the key for ever
        let mut held = HeldKey::default();
        held.observe(event(90, false), None, start);
        held.observe(event(90, false), keystroke, start + SAME_PRESS);
        assert!(held.captures());
    }

    // Each reader key has its own release, also when both are down at once.
    #[test]
    fn two_reader_keys_are_followed_apart() {
        let modifier = Some(KindGrab::Modifier);
        for (first, second) in [(118, 66), (66, 118)] {
            let now = Instant::now();
            let mut held = HeldKey::default();
            held.observe(event(first, false), modifier, now);
            held.observe(event(second, false), modifier, now);
            held.observe(event(first, true), modifier, now);
            assert!(held.is_down());
            let late = now + LIMIT_WITHOUT_EVENTS;
            let release = held.overdue(late).unwrap();
            assert_eq!(release.source_code, second);
            held.observe(release, modifier, late);
            assert!(!held.is_down() && held.overdue(late).is_none());
        }
    }
}
