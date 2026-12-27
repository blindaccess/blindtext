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

/// The reader key that is down, followed by key code because locks can change its symbol.
#[derive(Debug, Default)]
pub(super) struct HeldKey(Option<Hold>);

impl HeldKey {
    // A keystroke captures at once; a modifier only needs it from its first repetition.
    pub(super) fn observe(&mut self, event: EventKeyboard, kind: Option<KindGrab>, now: Instant) {
        let Some(hold) = &mut self.0 else {
            self.0 = kind.filter(|_| event.pressed_key()).map(|kind| Hold {
                press: event,
                kind,
                captures: kind == KindGrab::Keystroke,
                last_event: now,
                renewed: now,
            });
            return;
        };
        if hold.press.source_code == event.source_code {
            // Another key says nothing of this one, whose release may be lost.
            hold.last_event = now;
            if event.pressed_key() {
                hold.captures = true;
            } else {
                self.0 = None;
            }
        }
    }

    pub(super) const fn is_down(&self) -> bool {
        self.0.is_some()
    }

    pub(super) fn captures(&self) -> bool {
        self.0.is_some_and(|hold| hold.captures)
    }

    // The grabbed modifier has to leave the table before its release.
    pub(super) fn removes_modifiers(&self) -> bool {
        self.0
            .is_some_and(|hold| hold.captures && hold.kind == KindGrab::Modifier)
    }

    // The release of a key that has said nothing for too long, for everybody who believes it down.
    pub(super) fn overdue(&self, now: Instant) -> Option<EventKeyboard> {
        let is_late =
            |hold: &Hold| now.saturating_duration_since(hold.last_event) >= LIMIT_WITHOUT_EVENTS;
        let press = self.0.filter(is_late)?.press;
        Some(EventKeyboard {
            released_resource: true,
            ..press
        })
    }

    // Tell whether the capture needs a renewal.
    fn advance(&mut self, now: Instant) -> bool {
        let Some(hold) = &mut self.0 else {
            return false;
        };
        let due = hold.captures && now.saturating_duration_since(hold.renewed) >= RENEWAL;
        if due {
            hold.renewed = now;
        }
        due
    }

    // When to look at it again: to renew the capture, or because its release is missing.
    fn deadline(&self) -> Option<Instant> {
        let hold = self.0?;
        let overdue = hold.last_event.checked_add(LIMIT_WITHOUT_EVENTS);
        let renewal = hold.renewed.checked_add(RENEWAL);
        overdue
            .into_iter()
            .chain(renewal.filter(|_| hold.captures))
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
}
