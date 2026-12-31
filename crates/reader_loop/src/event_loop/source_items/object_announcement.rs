//! Application announcements with `Object:Announcement` (f20.035).

use crate::LoopError;
use application_layer::{
    known_objects::privacy::allows_provider_text,
    object_announcements::{
        announcement_class, announcement_text, desktop_label_class, take_place,
    },
    queries::EventBatch,
};
use domain::ReferenceObject;

use super::super::ReaderLoop;

mod unknown_source;
pub(in super::super) use unknown_source::UnknownSources;
use unknown_source::role_missing;

/// how many announcements of the same batch are spoken.
const ANNOUNCEMENTS_PER_BATCH: usize = 4;

impl ReaderLoop {
    /// says the batch's announcements: the polite ones are queued and the urgent ones interrupt.
    pub(super) fn say_announcements(&mut self) -> Result<(), LoopError> {
        let mut found = [None; ANNOUNCEMENTS_PER_BATCH];
        let mut lost = 0;
        let language = self.desk.language;
        let mirror = self.desk.live.service_ref().mirror();
        let focus = ReferenceObject {
            sender: self.desk.bus.as_str(),
            path: self.desk.path.as_str(),
        };
        let announcements = self
            .events
            .told()
            .filter(|(event, _)| allows_provider_text(mirror, event.source))
            .filter_map(|(event, _)| {
                let (told, class) =
                    announcement_text(&event, announcement_class(&event)?, language)?;
                Some(((told, false), class))
            });
        // Keep explicit announcements ahead of desktop labels.
        let labels = self
            .events
            .told()
            .filter(|(event, _)| allows_provider_text(mirror, event.source))
            .filter_map(|(event, _)| {
                let class = desktop_label_class(&event, mirror, focus)?;
                let (told, class) = announcement_text(&event, class, language)?;
                // the label of a dialog is only for who is in it
                Some(((told, event.source.sender == focus.sender), class))
            });
        for announcement in announcements.chain(labels) {
            lost += u32::from(!take_place(&mut found, announcement));
        }
        self.counters.rejections_queue += lost;
        self.hold_unknown_announcements();
        for (((source, phrase), is_of_dialog), class_kind) in found.iter().flatten() {
            if *is_of_dialog {
                self.speak_shown(source, phrase.as_str(), *class_kind)?;
            } else {
                self.speak_told(source, phrase.as_str(), *class_kind)?;
            }
        }
        Ok(())
    }

    // Keep the announcements whose object has no known role yet.
    fn hold_unknown_announcements(&mut self) {
        let mut unknown = [None; ANNOUNCEMENTS_PER_BATCH];
        let mut lost = 0;
        let language = self.desk.language;
        let mirror = self.desk.live.service_ref().mirror();
        let events = self
            .events
            .told()
            .filter(|(event, _)| role_missing(mirror, event.source))
            .filter_map(|(event, _)| {
                let class = announcement_class(&event)?;
                announcement_text(&event, class, language)
            });
        for announcement in events {
            lost += u32::from(!take_place(&mut unknown, announcement));
        }
        for announcement in unknown.into_iter().flatten() {
            let held = &mut self.announcement.unknown_sources;
            lost += u32::from(!held.hold(self.desk.live.service(), announcement));
        }
        self.counters.rejections_queue += lost;
    }

    /// Say the held announcements whose object turned out to be public.
    pub(super) fn advance_unknown_announcements(&mut self) -> Result<(), LoopError> {
        while let Some(((source, phrase), class_kind)) = self
            .announcement
            .unknown_sources
            .next_ready(self.desk.live.service())
        {
            self.speak_told(&source, phrase.as_str(), class_kind)?;
        }
        Ok(())
    }

    /// Forget the held announcements of the previous connection.
    pub(super) fn discard_unknown_announcements(&mut self) {
        let held = &mut self.announcement.unknown_sources;
        held.discard(self.desk.live.service());
    }
}
