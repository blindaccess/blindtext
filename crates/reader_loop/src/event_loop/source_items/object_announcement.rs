//! Application announcements with `Object:Announcement` (f20.035).

use crate::LoopError;
use application_layer::queries::EventBatch;
use std::fmt::Write as _;

use accessible_mirror::{
    Mirror,
    navigation_target::{HEIGHT_MAXIMUM, ancestors_in},
};
use domain::{
    AccessibleEvent, ChangeText, ClassAnnouncement, Happening, ObjectAddress, ObjectProperty,
    ReferenceObject, Role, State, is_gnome_shell, object_current, say_if_cut,
};
use messages::language::SessionLanguage;
use messages::screen_reader::sentence_cut;

use super::super::reverberation::allows_provider_text;
use super::super::{ReaderLoop, descendant::ancestor_check, overview::name_application};

mod unknown_source;
pub(in super::super) use unknown_source::UnknownSources;
use unknown_source::role_missing;

/// AT-SPI's urgent politeness; the polite one is 1.
const POLITENESS_ASSERTIVE: i32 = 2;
/// how many announcements of the same batch are spoken.
const ANNOUNCEMENTS_PER_BATCH: usize = 4;

type Phrase = super::NoticeText;

impl ReaderLoop {
    /// says the batch's announcements: the polite ones are queued and the urgent ones interrupt.
    pub(super) fn say_announcements(&mut self) -> Result<(), LoopError> {
        let mut found = [None; ANNOUNCEMENTS_PER_BATCH];
        let mut lost = 0;
        let language = self.language;
        let mirror = self.live.service_ref().mirror();
        let focus = ReferenceObject {
            sender: self.bus.as_str(),
            file_path: self.file_path.as_str(),
        };
        let announcements = self
            .verification_batch
            .told()
            .filter(|(event, _)| allows_provider_text(mirror, event.source))
            .filter_map(|(event, _)| {
                announcement_text(&event, announcement_class(&event)?, language)
            });
        // Keep explicit announcements ahead of desktop labels.
        let labels = self
            .verification_batch
            .told()
            .filter(|(event, _)| allows_provider_text(mirror, event.source))
            .filter_map(|(event, _)| {
                announcement_text(
                    &event,
                    desktop_label_class(&event, mirror, focus)?,
                    language,
                )
            });
        for announcement in announcements.chain(labels) {
            lost += u32::from(!take_place(&mut found, announcement));
        }
        self.counters.rejections_queue += lost;
        self.hold_unknown_announcements();
        for (phrase, class_kind) in found.iter().flatten() {
            self.speak_announcement(phrase.as_str(), *class_kind)?;
        }
        Ok(())
    }

    // Keep the announcements whose object has no known role yet.
    fn hold_unknown_announcements(&mut self) {
        let mut unknown: [Option<((ObjectAddress, Phrase), ClassAnnouncement)>;
            ANNOUNCEMENTS_PER_BATCH] = [None; ANNOUNCEMENTS_PER_BATCH];
        let mut lost = 0;
        let language = self.language;
        let mirror = self.live.service_ref().mirror();
        let events = self
            .verification_batch
            .told()
            .filter(|(event, _)| role_missing(mirror, event.source))
            .filter_map(|(event, _)| {
                let class = announcement_class(&event)?;
                let source = ObjectAddress::from_reference(event.source)?;
                let (phrase, class) = announcement_text(&event, class, language)?;
                Some(((source, phrase), class))
            });
        for announcement in events {
            lost += u32::from(!take_place(&mut unknown, announcement));
        }
        for ((source, phrase), class) in unknown.into_iter().flatten() {
            let held = &mut self.announcement.unknown_sources;
            lost += u32::from(!held.hold(self.live.service(), &source, (phrase, class)));
        }
        self.counters.rejections_queue += lost;
    }

    /// Say the held announcements whose object turned out to be public.
    pub(super) fn advance_unknown_announcements(&mut self) -> Result<(), LoopError> {
        while let Some((phrase, class_kind)) = self
            .announcement
            .unknown_sources
            .next_ready(self.live.service())
        {
            self.speak_announcement(phrase.as_str(), class_kind)?;
        }
        Ok(())
    }

    /// Forget the held announcements of the previous connection.
    pub(super) fn discard_unknown_announcements(&mut self) {
        let held = &mut self.announcement.unknown_sources;
        held.discard(self.live.service());
    }
}

// Keep an announcement in its order. An urgent one takes the place of the last polite one if there
// is no other. Tells whether nothing was lost.
fn take_place<T: Copy>(
    found: &mut [Option<(T, ClassAnnouncement)>],
    announcement: (T, ClassAnnouncement),
) -> bool {
    let is_urgent = |class| class == ClassAnnouncement::AnnouncementAssertive;
    if let Some(place) = found.iter_mut().find(|place| place.is_none()) {
        *place = Some(announcement);
        return true;
    }
    if is_urgent(announcement.1)
        && let Some(polite) = found
            .iter()
            .rposition(|place| place.is_some_and(|(_, class)| !is_urgent(class)))
    {
        found[polite..].rotate_left(1);
        if let Some(last) = found.last_mut() {
            *last = Some(announcement);
        }
    }
    false
}

// How an announcement is said, if the event is one.
fn announcement_class(event: &AccessibleEvent<'_>) -> Option<ClassAnnouncement> {
    match event.what {
        Happening::Announcement { urgency, .. } => Some(class_of(urgency)),
        _ => None,
    }
}

// Copy a provider announcement into bounded speech storage. One that does not fit says so.
fn announcement_text(
    event: &AccessibleEvent<'_>,
    class_kind: ClassAnnouncement,
    language: SessionLanguage,
) -> Option<(Phrase, ClassAnnouncement)> {
    let text = event.text()?.trim();
    let mut phrase = Phrase::new();
    phrase.write_str(text).ok()?;
    say_if_cut(&mut phrase, sentence_cut(language));
    (!phrase.is_empty()).then_some((phrase, class_kind))
}

// Classify text from the Shell dialog or the Xfwm selector.
fn desktop_label_class(
    event: &AccessibleEvent<'_>,
    mirror: &Mirror,
    focus: ReferenceObject<'_>,
) -> Option<ClassAnnouncement> {
    let source = event.source;
    match event.what {
        Happening::Property(ObjectProperty::Name, _) => shell_dialog_label(mirror, focus, source)
            .then_some(ClassAnnouncement::AnnouncementPolite),
        Happening::Text {
            change: ChangeText::Insertion,
            start: 0,
            ..
        } if xfwm_selector_label(mirror, source) => Some(ClassAnnouncement::Focus),
        _ => None,
    }
}

// Confirm that the replacement text belongs to a visible Xfwm label.
fn xfwm_selector_label(mirror: &Mirror, source: ReferenceObject<'_>) -> bool {
    name_application(mirror, source.sender) == Some("xfwm4")
        && mirror
            .id_of(source.sender, source.file_path)
            .and_then(|id| mirror.accessible_object(id))
            .is_some_and(|view| {
                view.role == Role::Caption
                    && view.states.includes(State::VisibleInScreen)
                    && object_current(view.states)
            })
}

// Accept visible GNOME Shell labels in the dialog containing the reading focus.
fn shell_dialog_label(
    mirror: &Mirror,
    focus: ReferenceObject<'_>,
    label: ReferenceObject<'_>,
) -> bool {
    if focus.sender != label.sender
        || focus.file_path == label.file_path
        || !is_gnome_shell(name_application(mirror, focus.sender))
    {
        return false;
    }
    let label = mirror
        .id_of(label.sender, label.file_path)
        .and_then(|id| mirror.accessible_object(id));
    let Some(label) = label.filter(|view| {
        view.role == Role::Caption
            && view.states.includes(State::VisibleInScreen)
            && object_current(view.states)
    }) else {
        return false;
    };
    let Some(focused) = mirror.id_of(focus.sender, focus.file_path) else {
        return false;
    };
    let mut ancestors = [focused; HEIGHT_MAXIMUM];
    let length = ancestors_in(mirror, focused, &mut ancestors);
    std::iter::once(focused)
        .chain(ancestors[..length].iter().rev().copied())
        .find(|&id| {
            mirror
                .accessible_object(id)
                .is_some_and(|view| view.role == Role::Dialog)
        })
        .is_some_and(|dialog| ancestor_check(mirror, dialog, label.id))
}

/// the voice class that corresponds to the announcement's politeness.
const fn class_of(politeness: i32) -> ClassAnnouncement {
    if politeness == POLITENESS_ASSERTIVE {
        ClassAnnouncement::AnnouncementAssertive
    } else {
        ClassAnnouncement::AnnouncementPolite
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use accessible_mirror::{LimitsMirror, Mirror, PATH_ROOT, interfaces::Interfaces};
    use domain::{ClassAnnouncement, EventText, ReferenceObject, Role, State, StateSet};

    use super::{
        AccessibleEvent, Happening, SessionLanguage, announcement_text, class_of,
        shell_dialog_label, take_place,
    };

    #[test]
    fn politeness_picks_the_class() {
        assert_eq!(class_of(2), ClassAnnouncement::AnnouncementAssertive);
        assert_eq!(class_of(1), ClassAnnouncement::AnnouncementPolite);
        assert_eq!(class_of(0), ClassAnnouncement::AnnouncementPolite);
    }

    // An urgent announcement that comes after four polite ones is not the one that is lost.
    #[test]
    fn an_urgent_announcement_always_has_a_place() {
        let polite = ClassAnnouncement::AnnouncementPolite;
        let urgent = ClassAnnouncement::AnnouncementAssertive;
        let mut found = [None; 3];
        for (text, class, kept) in [
            ("a", polite, true),
            ("b", urgent, true),
            ("c", polite, true),
            ("d", polite, false),
            ("e", urgent, false),
            ("f", urgent, false),
            ("g", urgent, false),
        ] {
            assert_eq!(take_place(&mut found, (text, class)), kept);
        }
        let texts: Vec<_> = found.iter().flatten().map(|(text, _)| *text).collect();
        assert_eq!(texts, ["b", "e", "f"]);
    }

    // The end of a long announcement may change what it means, so its lack is told.
    #[test]
    fn a_long_announcement_says_that_there_is_more() {
        let long = format!("{}with errors", "Operation completed. ".repeat(60));
        for (text, is_cut) in [("Saved", false), (long.as_str(), true)] {
            let text = EventText::new(Some(text.as_bytes()));
            let event = AccessibleEvent {
                source: ReferenceObject {
                    sender: ":1.7",
                    file_path: "/status",
                },
                what: Happening::Announcement { urgency: 1, text },
                is_system: false,
            };
            let class = ClassAnnouncement::AnnouncementPolite;
            let (said, _) = announcement_text(&event, class, SessionLanguage::English).unwrap();
            assert_eq!(said.as_str().ends_with("There is more text."), is_cut);
        }
    }

    // GNOME can briefly focus the dialog itself while restoring its editor.
    #[test]
    fn label_can_announce_when_its_dialog_has_focus() {
        let mut mirror = Mirror::new(LimitsMirror {
            applications: 1,
            objects_per_application: 8,
            bytes_arena: 4096,
        })
        .unwrap();
        let sender = ":1.7";
        mirror.register_application(sender).unwrap();
        let mut states = StateSet::default();
        states.insert_item(State::VisibleInScreen);
        for (path, name, parent, role) in [
            (
                PATH_ROOT,
                "gnome-shell",
                "/org/a11y/atspi/null",
                Role::ApplicationInstance,
            ),
            ("/dialog", "", PATH_ROOT, Role::Dialog),
            ("/other", "", PATH_ROOT, Role::Dialog),
            ("/label", "", "/dialog", Role::Caption),
        ] {
            let mut object = mirror.edit(sender, path).unwrap();
            object.index_card(name, "", 0, Some((sender, parent)));
            object.role(role.input_value());
            object.states(states);
            object.interfaces(Interfaces::default());
        }
        let reference = |file_path| ReferenceObject { sender, file_path };
        assert!(shell_dialog_label(
            &mirror,
            reference("/dialog"),
            reference("/label")
        ));
        assert!(!shell_dialog_label(
            &mirror,
            reference("/other"),
            reference("/label")
        ));
    }
}
