//! When the overview of GNOME Shell opens, which its panel only tells by being visible.

use std::time::Instant;

use accessible_mirror::Mirror;
use domain::{AccessibleEvent, Happening, ObjectId, State, is_view_general};

use crate::known_objects::shell::name_application;

/// The overview that has just appeared.
#[derive(Clone, Copy, Debug)]
pub struct OverviewOpening {
    pub panel: ObjectId,
    pub received_message: Instant,
}

/// The overview that was said and the one that has just appeared.
#[derive(Debug, Default)]
pub struct ShellOverview {
    announced: Option<ObjectId>,
    opening: Option<OverviewOpening>,
    /// The cause of the phrase of the last opening, which may wait for the voice.
    phrase: Option<u32>,
}

impl ShellOverview {
    /// Takes an event that may show or hide the overview.
    pub fn observe(
        &mut self,
        event: &AccessibleEvent<'_>,
        mirror: &Mirror,
        received_message: Instant,
    ) {
        let Happening::State {
            state: State::VisibleInScreen,
            is_on,
        } = event.what
        else {
            return;
        };
        let bus = event.source.sender;
        let Some(view) = mirror
            .id_of(bus, event.source.path)
            .and_then(|id| mirror.accessible_object(id))
            .filter(|view| !view.defunct())
            .map(|view| view.as_domain())
        else {
            return;
        };
        if !is_view_general(name_application(mirror, bus), view.role, view.object_name) {
            return;
        }
        self.update_visibility(view.id, is_on, received_message);
    }

    // Follow a panel of the overview that appears or goes away.
    fn update_visibility(&mut self, panel: ObjectId, visible: bool, received_message: Instant) {
        if visible {
            if self.announced != Some(panel) {
                self.opening = Some(OverviewOpening {
                    panel,
                    received_message,
                });
            }
        } else {
            self.opening.take_if(|opening| opening.panel == panel);
            self.announced.take_if(|id| *id == panel);
        }
    }

    /// Takes the opening that nobody has said.
    pub const fn take_opening(&mut self) -> Option<OverviewOpening> {
        self.opening.take()
    }

    /// The overview that is open and was said.
    #[must_use]
    pub const fn announced(&self) -> Option<ObjectId> {
        self.announced
    }

    /// The opening of a panel was said, or its phrase waits for the voice.
    pub const fn note_announced(&mut self, panel: ObjectId, cause: u32) {
        self.announced = Some(panel);
        self.phrase = Some(cause);
    }

    /// Tells whether a phrase that waits tells the opening of an overview that has closed.
    #[must_use]
    pub fn is_over(&self, cause: u32) -> bool {
        self.announced.is_none() && self.phrase == Some(cause)
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    #[test]
    fn each_opening_is_announced_and_discarded_if_panel_hides() {
        let panel = ObjectId::new(1).unwrap();
        let currently = Instant::now();
        let mut view = ShellOverview::default();
        view.update_visibility(panel, true, currently);
        assert_eq!(
            view.take_opening().map(|opening| opening.panel),
            Some(panel)
        );
        view.note_announced(panel, 7);
        assert!(!view.is_over(7));
        view.update_visibility(panel, true, currently);
        assert!(view.take_opening().is_none());
        view.update_visibility(panel, false, currently);
        assert_eq!(view.announced(), None);
        assert!(view.is_over(7) && !view.is_over(8));
        view.update_visibility(panel, true, currently);
        assert!(view.take_opening().is_some());
        view.update_visibility(panel, true, currently);
        view.update_visibility(panel, false, currently);
        assert!(view.take_opening().is_none());
    }
}
