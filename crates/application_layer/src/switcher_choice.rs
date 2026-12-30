//! The application that the user chooses in the switcher of the desktop, until its name is on its way.

use std::time::{Duration, Instant};

use accessible_mirror::Mirror;
use domain::{AccessibleEvent, ObjectAddress, ReferenceObject, Role, State, is_gnome_shell};

use crate::known_objects::shell::name_application;

/// How long a choice waits to be asked. Its application may not be known yet, and the desktop has no room
/// for another question while its switcher opens.
const LONGEST_WAIT: Duration = Duration::from_secs(3);

/// The last choice, if its name has not been asked.
#[derive(Clone, Copy, Debug, Default)]
pub struct SwitcherChoice(Option<(ObjectAddress, Instant)>);

impl SwitcherChoice {
    /// Takes the button that the switcher marked, in the place of the one before.
    pub fn choose(&mut self, button: Option<ObjectAddress>, now: Instant) {
        self.0 = button.map(|button| (button, now));
    }

    /// An application takes the focus. The chosen window says its own name with it, and only a focus of
    /// the desktop itself leaves the choice.
    pub fn note_focus(&mut self, sender: &str) {
        if !self.is_from(sender) {
            self.clear();
        }
    }

    /// The button to ask about, unless it has waited too long.
    pub fn wanted(&mut self, now: Instant) -> Option<ObjectAddress> {
        self.0
            .take_if(|(_, since)| now.duration_since(*since) > LONGEST_WAIT);
        self.0.map(|(button, _)| button)
    }

    /// Tells whether the choice is of an application.
    #[must_use]
    pub fn is_from(&self, sender: &str) -> bool {
        self.0
            .is_some_and(|(button, _)| button.as_reference().sender == sender)
    }

    /// Leaves the choice.
    pub const fn clear(&mut self) {
        self.0 = None;
    }
}

/// Recognizes the unnamed button that GNOME Shell marks when switching application.
#[must_use]
pub fn switcher_choice<'a>(
    event: &AccessibleEvent<'a>,
    mirror: &Mirror,
) -> Option<ReferenceObject<'a>> {
    let source = event.source;
    (is_choice(event) && is_switcher_button(source, mirror)).then_some(source)
}

/// Tells whether something was chosen, in any application.
#[must_use]
pub fn is_choice(event: &AccessibleEvent<'_>) -> bool {
    event.turns(State::Picked, true)
}

/// Tells whether an object of the desktop may be a button of its switcher.
#[must_use]
pub fn is_switcher_button(source: ReferenceObject<'_>, mirror: &Mirror) -> bool {
    if !is_gnome_shell(name_application(mirror, source.sender)) {
        return false;
    }
    let known = mirror
        .id_of(source.sender, source.path)
        .and_then(|id| mirror.accessible_object(id))
        .map(|view| view.as_domain());
    match known {
        Some(object) if object.role != Role::Unknown => {
            object.role == Role::ControlButton
                && object.object_name.is_none_or(|name| name.trim().is_empty())
        }
        _ => true,
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    const DESKTOP: &str = ":1.1";

    fn button(path: &str) -> Option<ObjectAddress> {
        ObjectAddress::from_reference(ReferenceObject {
            sender: DESKTOP,
            path,
        })
    }

    // Alt+Tab goes on, and only the last button matters.
    #[test]
    fn the_last_choice_is_asked_for_a_while() {
        let now = Instant::now();
        let mut choice = SwitcherChoice::default();
        assert_eq!(choice.wanted(now), None);
        for path in ["/one", "/two"] {
            choice.choose(button(path), now);
        }
        // it is there until its name is on its way
        for _ in 0..2 {
            assert_eq!(choice.wanted(now + LONGEST_WAIT), button("/two"));
        }
        let late = now + LONGEST_WAIT + Duration::from_millis(1);
        assert_eq!(choice.wanted(late), None);
        assert_eq!(choice.wanted(now), None);
    }

    // The window that was chosen says its name with its focus.
    #[test]
    fn the_focus_of_the_window_leaves_the_choice() {
        let now = Instant::now();
        let mut choice = SwitcherChoice::default();
        choice.choose(button("/one"), now);
        choice.note_focus(DESKTOP);
        assert!(choice.is_from(DESKTOP) && !choice.is_from(":1.7"));
        choice.note_focus(":1.7");
        assert_eq!(choice.wanted(now), None);
    }
}
