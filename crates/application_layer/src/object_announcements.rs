//! Which words of an application are an announcement, and how each one is said.

use std::fmt::Write as _;

use accessible_mirror::{
    Mirror,
    navigation_target::{HEIGHT_MAXIMUM, ancestors_in},
};
use domain::{
    AccessibleEvent, ChangeText, ClassAnnouncement, Happening, ObjectAddress, ObjectProperty,
    ReferenceObject, Role, State, is_gnome_shell, object_current, say_if_cut,
};
use messages::{language::SessionLanguage, screen_reader::sentence_cut};

use crate::{
    known_objects::{ancestry::ancestor_check, shell::name_application},
    waiting_speech::NoticeText,
};

/// AT-SPI's urgent politeness; the polite one is 1.
const POLITENESS_ASSERTIVE: i32 = 2;

/// What an object says by itself. The object goes with it, because it may become a password.
pub type ToldText = (ObjectAddress, NoticeText);

/// Keeps an announcement in its order. An urgent one takes the place of the last polite one if there
/// is no other. Tells whether nothing was lost.
pub fn take_place<T: Copy>(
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

/// How an announcement is said, if the event is one.
#[must_use]
pub fn announcement_class(event: &AccessibleEvent<'_>) -> Option<ClassAnnouncement> {
    match event.what {
        Happening::Announcement { urgency, .. } => Some(class_of(urgency)),
        _ => None,
    }
}

/// Copies the words of an application into bounded storage. One that does not fit says so.
#[must_use]
pub fn announcement_text(
    event: &AccessibleEvent<'_>,
    class_kind: ClassAnnouncement,
    language: SessionLanguage,
) -> Option<(ToldText, ClassAnnouncement)> {
    let source = ObjectAddress::from_reference(event.source)?;
    let text = event.text()?.trim();
    let mut phrase = NoticeText::new();
    phrase.write_str(text).ok()?;
    say_if_cut(&mut phrase, sentence_cut(language));
    (!phrase.is_empty()).then_some(((source, phrase), class_kind))
}

/// Classifies the text of a dialog of GNOME Shell or of the window selector of Xfce.
#[must_use]
pub fn desktop_label_class(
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
            .id_of(source.sender, source.path)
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
        || focus.path == label.path
        || !is_gnome_shell(name_application(mirror, focus.sender))
    {
        return false;
    }
    let label = mirror
        .id_of(label.sender, label.path)
        .and_then(|id| mirror.accessible_object(id));
    let Some(label) = label.filter(|view| {
        view.role == Role::Caption
            && view.states.includes(State::VisibleInScreen)
            && object_current(view.states)
    }) else {
        return false;
    };
    let Some(focused) = mirror.id_of(focus.sender, focus.path) else {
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
mod test_suite {
    use accessible_mirror::{LimitsMirror, PATH_ROOT, interfaces::Interfaces};
    use domain::{EventText, StateSet};

    use super::*;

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
                    path: "/status",
                },
                what: Happening::Announcement { urgency: 1, text },
                is_system: false,
            };
            let class = ClassAnnouncement::AnnouncementPolite;
            let ((_, said), _) =
                announcement_text(&event, class, SessionLanguage::English).unwrap();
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
            object.role(role.number());
            object.states(states);
            object.interfaces(Interfaces::default());
        }
        let reference = |file_path| ReferenceObject {
            sender,
            path: file_path,
        };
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
