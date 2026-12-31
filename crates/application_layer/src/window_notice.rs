//! The window that was activated and waits a moment for its focus, which says it better.
//!
//! If no focus comes, as in a window with nothing to focus, the window is said alone. A focus of any window
//! leaves the notice: to say the old window after it would confuse.

use std::time::{Duration, Instant};

use domain::{ObjectAddress, ReferenceObject, TextFixed};

use crate::prepared_windows::TITLE_BYTES;

/// How long the focus of the activated window is awaited before the window is said alone.
const FOCUS_WAIT: Duration = Duration::from_millis(150);

/// How many times the card of a window is awaited before its title is said as it came.
const MOST_WAITS: u8 = 6;

/// A window that was activated.
#[derive(Clone, Debug)]
pub struct ActivatedWindow {
    address: ObjectAddress,
    title: TextFixed<TITLE_BYTES>,
    deadline: Instant,
    /// The waits for the card of the window, once its focus did not come.
    waits: u8,
}

impl ActivatedWindow {
    /// The title that the activation brought.
    #[must_use]
    pub fn title(&self) -> &str {
        self.title.as_str()
    }

    /// The window itself, to know it among the ancestors of a later control.
    #[must_use]
    pub const fn address(&self) -> &ObjectAddress {
        &self.address
    }
}

/// The last activated window, while its focus has not come.
#[derive(Debug, Default)]
pub struct WindowNotice(Option<ActivatedWindow>);

impl WindowNotice {
    /// Waits for the focus of a window, in the place of the one before.
    pub fn await_focus(
        &mut self,
        address: ObjectAddress,
        title: &TextFixed<TITLE_BYTES>,
        now: Instant,
    ) {
        self.0 = Some(ActivatedWindow {
            address,
            title: *title,
            deadline: now + FOCUS_WAIT,
            waits: 0,
        });
    }

    /// Waits a bit more for the card of a window that nobody knows yet. Tells whether it still waits.
    pub fn await_card(&mut self, mut window: ActivatedWindow, now: Instant) -> bool {
        window.waits += 1;
        window.deadline = now + FOCUS_WAIT;
        let waits = window.waits <= MOST_WAITS;
        if waits {
            self.0 = Some(window);
        }
        waits
    }

    /// Leaves the notice, because a focus came or the window was already said.
    pub const fn clear(&mut self) {
        self.0 = None;
    }

    /// A window is not in front any more.
    pub fn leave(&mut self, window: ReferenceObject<'_>) {
        self.0
            .take_if(|waiting| waiting.address.as_reference() == window);
    }

    /// When the window is said alone.
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        self.0.as_ref().map(|window| window.deadline)
    }

    /// Takes the window whose focus did not come in time.
    pub fn take_due(&mut self, now: Instant) -> Option<ActivatedWindow> {
        self.0.take_if(|window| now >= window.deadline)
    }

    /// A focus came: takes its window if it is of the same application and its whole title is known.
    pub fn take_titled(&mut self, sender: &str, now: Instant) -> Option<ActivatedWindow> {
        self.0.take().filter(|window| {
            window.address.as_reference().sender == sender
                && !window.title.is_empty()
                && !window.title.trimmed()
                && now <= window.deadline
        })
    }
}

#[cfg(test)]
mod test_suite {
    use std::fmt::Write as _;

    use super::*;

    const WINDOW: ReferenceObject<'_> = ReferenceObject {
        sender: ":1.7",
        path: "/window",
    };

    fn activated(title: &str, now: Instant) -> WindowNotice {
        let mut notice = WindowNotice::default();
        let mut text = TextFixed::new();
        text.write_str(title).unwrap();
        notice.await_focus(ObjectAddress::from_reference(WINDOW).unwrap(), &text, now);
        notice
    }

    #[test]
    fn a_window_without_focus_is_said_alone_in_time() {
        let now = Instant::now();
        let mut notice = activated("Mail", now);
        assert!(notice.take_due(now).is_none());
        let window = notice.take_due(notice.deadline().unwrap()).unwrap();
        assert_eq!(window.title(), "Mail");
        assert_eq!(window.address().as_reference(), WINDOW);
        assert_eq!(notice.deadline(), None);
    }

    // The card of the window comes late: the notice waits for it, but not for ever, and goes with the window.
    #[test]
    fn a_window_without_a_card_is_awaited() {
        let mut notice = activated("Mail", Instant::now());
        for turn in 1..=MOST_WAITS + 1 {
            let due = notice.deadline().unwrap();
            let window = notice.take_due(due).unwrap();
            assert_eq!(notice.await_card(window, due), turn <= MOST_WAITS);
        }
        assert_eq!(notice.deadline(), None);
        let mut notice = activated("Mail", Instant::now());
        let due = notice.deadline().unwrap();
        let window = notice.take_due(due).unwrap();
        assert!(notice.await_card(window, due));
        notice.leave(WINDOW);
        assert_eq!(notice.deadline(), None);
    }

    // Only the window that goes away leaves its notice.
    #[test]
    fn a_window_that_goes_away_is_not_said() {
        let mut notice = activated("Mail", Instant::now());
        notice.leave(ReferenceObject {
            path: "/other",
            ..WINDOW
        });
        assert!(notice.deadline().is_some());
        notice.leave(WINDOW);
        assert_eq!(notice.deadline(), None);
    }

    // The title goes with a focus of its application, whole and soon. Any other focus leaves it.
    #[test]
    fn a_title_only_goes_with_its_own_focus() {
        let now = Instant::now();
        let late = now + FOCUS_WAIT * 2;
        let long = "a".repeat(TITLE_BYTES + 1);
        for (title, sender, when, is_taken) in [
            ("Mail", WINDOW.sender, now, true),
            ("Mail", ":1.9", now, false),
            ("Mail", WINDOW.sender, late, false),
            ("", WINDOW.sender, now, false),
            (&long, WINDOW.sender, now, false),
        ] {
            let mut notice = activated(title, now);
            assert_eq!(notice.take_titled(sender, when).is_some(), is_taken);
            assert_eq!(notice.deadline(), None);
        }
    }
}
