//! Selects text events of the active web document.

use std::fmt::Write as _;

use accessible_mirror::{
    Mirror, ViewObject,
    live_attributes::{LiveAttributes, knows_live_attributes},
    option_flags,
};
use domain::{
    AccessibleEvent, ChangeText, ChildChange, ElectronApplication, Happening, LiveChange,
    ObjectAddress, ObjectId, ReferenceObject, Role, State,
};

use super::{
    Change, ChangedContent,
    permissions::{has_old_name, is_settled, known, permitted_source},
};
use crate::{
    known_objects::{ancestry::ancestor_check, shell::name_application},
    waiting_speech::NoticeText as Phrase,
};

/// The mark of an object inside a text.
pub const EMBEDDED: char = '\u{fffc}';

/// Selects the signals that may include a region's content.
#[must_use]
pub fn content_of<'a>(event: &AccessibleEvent<'a>) -> Option<(LiveChange, ChangedContent<'a>)> {
    Some(match event.what {
        Happening::Text {
            change,
            start,
            text,
            ..
        } => {
            let kind = match change {
                ChangeText::Insertion => LiveChange::Text,
                ChangeText::Deletion => LiveChange::Removal,
            };
            (kind, words_of(text.read()?, start)?)
        }
        Happening::Child(change, Some(child)) => {
            let kind = match change {
                ChildChange::Added => LiveChange::Addition,
                ChildChange::Removed => LiveChange::Removal,
                ChildChange::Other => return None,
            };
            (kind, ChangedContent::Child(child))
        }
        Happening::State {
            state: State::VisibleInScreen,
            is_on: true,
        } => (LiveChange::Addition, ChangedContent::Alert),
        _ => return None,
    })
}

// Omit a slice with only embedded objects: each object has its own event.
fn words_of(text: &str, start: i32) -> Option<ChangedContent<'_>> {
    text.contains(|letter: char| letter != EMBEDDED && !letter.is_whitespace())
        .then_some(ChangedContent::Text(text, start))
}

/// Rejects changes that already have a current, irrelevant live-region policy.
#[must_use]
pub fn may_announce(
    mirror: &Mirror,
    emitter: ReferenceObject<'_>,
    (kind, content): (LiveChange, ChangedContent<'_>),
) -> bool {
    let Some(view) = mirror
        .id_of(emitter.sender, emitter.path)
        .and_then(|id| mirror.accessible_object(id))
    else {
        return true;
    };
    if matches!(content, ChangedContent::Alert) {
        // Firefox tells of an alert only once, and its role may still be the one from before.
        return view.role == Role::Alert || view.obsolete(option_flags::OBSOLETE_ROLE);
    }
    !knows_live_attributes(mirror, &view)
        || mirror
            .attributes(view.id)
            .and_then(|attributes| LiveAttributes::from_attributes(&attributes))
            .is_some_and(|attributes| attributes.region.relevance.includes(kind))
}

/// Tells whether the policy of an object is known, and asks for this kind of change.
#[must_use]
pub fn surely_announces(
    mirror: &Mirror,
    emitter: ReferenceObject<'_>,
    change: (LiveChange, ChangedContent<'_>),
) -> bool {
    let view = mirror
        .id_of(emitter.sender, emitter.path)
        .and_then(|id| mirror.accessible_object(id));
    let is_known = |view: ViewObject<'_>| match change.1 {
        ChangedContent::Alert => !view.obsolete(option_flags::OBSOLETE_ROLE),
        ChangedContent::Text(..) | ChangedContent::Child(_) => knows_live_attributes(mirror, &view),
    };
    view.is_some_and(is_known) && may_announce(mirror, emitter, change)
}

/// Identifies the alert inside the VS Code diagnostic tooltip.
#[must_use]
pub fn is_marker_message(mirror: &Mirror, object: ObjectId) -> bool {
    let Some(view) = mirror.accessible_object(object) else {
        return false;
    };
    if view.role != Role::Notification || !has_class(mirror, object, "message") {
        return false;
    }
    is_code_application(mirror, object)
        && view
            .parent_node
            .and_then(|parent| mirror.accessible_object(parent)?.parent_node)
            .and_then(|parent| mirror.accessible_object(parent))
            .is_some_and(|parent| parent.role == Role::MessagePopup)
}

/// Recognizes the alternating status regions of VS Code.
#[must_use]
pub fn is_code_status(mirror: &Mirror, object: ObjectId) -> bool {
    has_class(mirror, object, "monaco-status") && is_code_application(mirror, object)
}

// Identify VS Code using the existing application root.
fn is_code_application(mirror: &Mirror, object: ObjectId) -> bool {
    let application = mirror
        .reference(object)
        .and_then(|(bus, _)| name_application(mirror, bus));
    application.and_then(ElectronApplication::from_root_name)
        == Some(ElectronApplication::VisualStudioCode)
}

// Read the current class of a live-region source.
fn has_class(mirror: &Mirror, object: ObjectId, class: &str) -> bool {
    mirror.accessible_object(object).is_some_and(|view| {
        !view.obsolete(option_flags::OBSOLETE_ATTRIBUTES)
            && mirror.attributes(object).is_some_and(|attributes| {
                attributes.retrieve_value("class").is_some_and(|classes| {
                    classes.split_ascii_whitespace().any(|value| value == class)
                })
            })
    })
}

/// Source of the change and its content, with the maximum size of an utterance.
pub struct RegionChange {
    pub source: ObjectId,
    pub kind: LiveChange,
    pub text: Phrase,
    pub child: Option<ObjectId>,
    /// An alert is said whole, whatever its attributes.
    pub alert: bool,
    /// The text begins where the one of its source does, so the source holds nothing before it.
    pub from_start: bool,
}

impl RegionChange {
    /// Verifies that the source is in the active document.
    #[must_use]
    pub fn new(
        mirror: &Mirror,
        document: ObjectId,
        emitter: ReferenceObject<'_>,
        kind: LiveChange,
        content: ChangedContent<'_>,
    ) -> Option<Self> {
        let source = permitted_source(mirror, document, emitter)?;
        let mut text = Phrase::new();
        let child = match content {
            ChangedContent::Text(value, _) => {
                text.write_str(value.trim()).ok()?;
                text.drop_cut_word();
                None
            }
            ChangedContent::Child(child) => {
                let id = permitted_source(mirror, document, child)?;
                Some(id)
            }
            ChangedContent::Alert => {
                if mirror.accessible_object(source)?.role != Role::Alert {
                    return None;
                }
                None
            }
        };
        Some(Self {
            source,
            kind,
            text,
            child,
            alert: matches!(content, ChangedContent::Alert),
            from_start: matches!(content, ChangedContent::Text(_, 0)),
        })
    }

    /// The inserted words without the marks of the objects among them.
    #[must_use]
    pub fn words(&self) -> Option<Phrase> {
        let mut words = Phrase::new();
        for part in self.text.as_str().split(EMBEDDED).map(str::trim) {
            let space = if words.is_empty() || part.is_empty() {
                ""
            } else {
                " "
            };
            write!(words, "{space}{part}").ok()?;
        }
        if self.text.trimmed() {
            words.note_missing();
        }
        (!words.is_empty()).then_some(words)
    }
}

/// Change of an object the mirror does not know: it is validated after loading.
pub struct UnresolvedChange {
    /// The page of the focus, unless nobody can tell it yet.
    pub document: Option<ObjectId>,
    emitter: ObjectAddress,
    pub kind: LiveChange,
    child: Option<ObjectAddress>,
    alert: bool,
    pub attempts: u8,
}

impl UnresolvedChange {
    /// Queues references only until the role is known.
    #[must_use]
    pub fn new(
        (application, document): (&str, Option<ObjectId>),
        emitter: ReferenceObject<'_>,
        kind: LiveChange,
        content: ChangedContent<'_>,
    ) -> Option<Self> {
        if application != emitter.sender {
            return None;
        }
        let child = match content {
            // A deleted slice cannot be recovered from the current object.
            ChangedContent::Text(..) if kind == LiveChange::Removal => return None,
            ChangedContent::Text(..) | ChangedContent::Alert => None,
            ChangedContent::Child(child) => Some(ObjectAddress::from_reference(child)?),
        };
        Some(Self {
            document,
            emitter: ObjectAddress::from_reference(emitter)?,
            kind,
            child,
            alert: matches!(content, ChangedContent::Alert),
            attempts: 0,
        })
    }

    /// Returns the first reference the mirror does not yet have complete.
    #[must_use]
    pub fn unknown(&self, mirror: &Mirror) -> Option<ObjectAddress> {
        std::iter::once(&self.emitter)
            .chain(self.child.as_ref())
            .find(|address| {
                let reference = address.as_reference();
                !is_settled(mirror, reference) || self.alert && has_old_name(mirror, reference)
            })
            .copied()
    }

    /// Applies the same checks as to an already known object.
    #[must_use]
    pub fn validate(&self, mirror: &Mirror) -> Option<RegionChange> {
        // Read the current object only after validating its role and document.
        let target = self.child.as_ref().unwrap_or(&self.emitter);
        let content = if self.alert {
            ChangedContent::Alert
        } else {
            ChangedContent::Child(target.as_reference())
        };
        RegionChange::new(
            mirror,
            self.document?,
            self.emitter.as_reference(),
            self.kind,
            content,
        )
    }
}

/// Tells if another change surely has what this one says, or will be read whole with it. One whose policy
/// is still to be asked may say nothing, so both go on, and what is repeated is left out when it is said.
#[must_use]
pub fn is_told_by_another(
    mirror: &Mirror,
    changes: &[Change<'_>],
    (emitter, kind, content): Change<'_>,
) -> bool {
    match content {
        // the object that was added does not have any more the words that went away
        ChangedContent::Text(..) => {
            kind != LiveChange::Removal && within_addition(mirror, changes, emitter)
        }
        ChangedContent::Child(_) => {
            kind == LiveChange::Addition && within_rewrite(mirror, changes, emitter)
        }
        ChangedContent::Alert => false,
    }
}

// Tell if the batch also has the whole text of the object, with a mark for each one inside it.
fn within_rewrite(mirror: &Mirror, changes: &[Change<'_>], parent: ReferenceObject<'_>) -> bool {
    changes.iter().any(|&(emitter, kind, content)| {
        emitter == parent
            && kind == LiveChange::Text
            && matches!(content, ChangedContent::Text(words, 0) if words.contains(EMBEDDED))
            && surely_announces(mirror, emitter, (kind, content))
    })
}

// Tell if the batch also adds, as a whole, the object that holds this text.
fn within_addition(mirror: &Mirror, changes: &[Change<'_>], emitter: ReferenceObject<'_>) -> bool {
    let Some(source) = mirror.id_of(emitter.sender, emitter.path) else {
        return false;
    };
    changes.iter().any(|&(parent, kind, content)| {
        let ChangedContent::Child(child) = content else {
            return false;
        };
        kind == LiveChange::Addition
            && known(mirror, parent)
            && surely_announces(mirror, parent, (kind, content))
            && mirror
                .id_of(child.sender, child.path)
                .is_some_and(|child| child == source || ancestor_check(mirror, child, source))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use accessible_mirror::test_objects::{declare_old, web_page};
    use accessible_mirror::{LimitsMirror, interfaces::Interfaces};
    use domain::StateSet;

    const SENDER: &str = ":1.7";

    // Resolve a synthetic edit only after the provider reports its role.
    #[test]
    fn uncached_password_edits_are_rejected() {
        let mut mirror = Mirror::new(LimitsMirror {
            applications: 1,
            objects_per_application: 8,
            bytes_arena: 4096,
        })
        .unwrap();
        let sender = SENDER;
        mirror.register_application(sender).unwrap();
        let emitter = ReferenceObject {
            sender,
            path: "/field",
        };
        let mut states = StateSet::default();
        states.insert_item(State::VisibleInScreen);
        {
            let mut page = mirror.edit(sender, "/page").unwrap();
            page.index_card("", "", 0, Some((sender, "/window")));
            page.role(Role::DocumentWeb.number());
            page.states(states);
            page.interfaces(Interfaces::default());
        }
        let document = mirror.id_of(sender, "/page").unwrap();
        let edit = |kind| {
            let content = ChangedContent::Text("synthetic", 0);
            UnresolvedChange::new((sender, Some(document)), emitter, kind, content)
        };
        assert!(edit(LiveChange::Removal).is_none());
        let pending = edit(LiveChange::Text).unwrap();
        assert!(pending.unknown(&mirror).is_some());
        {
            let mut field = mirror.edit(sender, emitter.path).unwrap();
            field.index_card("", "", 0, Some((sender, "/page")));
            field.role(Role::FieldOfPassword.number());
            field.states(states);
            field.interfaces(Interfaces::default());
        }
        assert!(pending.unknown(&mirror).is_none());
        assert!(pending.validate(&mirror).is_none());
        // Embedded anchors use the same role check before reading text.
        assert!(permitted_source(&mirror, document, emitter).is_none());
    }

    // A message with an icon or a link among its words comes with a mark in their place.
    #[test]
    fn a_change_keeps_the_words_around_its_objects() {
        let mirror = web_page(SENDER, "/page", &["/message"]);
        let document = mirror.id_of(SENDER, "/page").unwrap();
        let emitter = ReferenceObject {
            sender: SENDER,
            path: "/message",
        };
        let change = |text, start| {
            let content = ChangedContent::Text(text, start);
            RegionChange::new(&mirror, document, emitter, LiveChange::Text, content).unwrap()
        };
        let mixed = change("Payment failed \u{fffc} try again\u{fffc}", 0);
        assert_eq!(mixed.words().unwrap().as_str(), "Payment failed try again");
        assert!(mixed.from_start && !change("more", 12).from_start);
        assert!(change("\u{fffc}", 0).words().is_none());
    }

    // An alert that appears again may have another name, so the one from before is not said.
    #[test]
    fn an_alert_with_an_old_name_is_asked_again() {
        let mut mirror = web_page(SENDER, "/page", &["/alert"]);
        {
            let mut alert = mirror.edit(SENDER, "/alert").unwrap();
            alert.index_card("Saved", "", 0, Some((SENDER, "/page")));
            alert.role(Role::Alert.number());
        }
        let document = mirror.id_of(SENDER, "/page").unwrap();
        let emitter = ReferenceObject {
            sender: SENDER,
            path: "/alert",
        };
        let is_unknown = |mirror: &Mirror, content| {
            let page = (SENDER, Some(document));
            UnresolvedChange::new(page, emitter, LiveChange::Addition, content)
                .unwrap()
                .unknown(mirror)
                .is_some()
        };
        assert!(!is_unknown(&mirror, ChangedContent::Alert));
        declare_old(&mut mirror, SENDER, "/alert", "accessible-name");
        assert!(is_unknown(&mirror, ChangedContent::Alert));
        // a change that brings its own text does not need the name
        assert!(!is_unknown(&mirror, ChangedContent::Text("Saved", 0)));
    }

    // Firefox tells of an alert once, when its role may still be the one of the panel that it was.
    #[test]
    fn an_alert_with_an_old_role_is_asked_first() {
        let object = ReferenceObject {
            sender: SENDER,
            path: "/box",
        };
        let showing = (LiveChange::Addition, ChangedContent::Alert);
        let mut mirror = web_page(SENDER, "/page", &["/box"]);
        assert!(!may_announce(&mirror, object, showing));
        declare_old(&mut mirror, SENDER, "/box", "accessible-role");
        assert!(may_announce(&mirror, object, showing));
        assert!(!surely_announces(&mirror, object, showing) && !is_settled(&mirror, object));
        for (role, is_alert) in [(Role::Alert, true), (Role::Panel, false)] {
            let question = mirror.new_question();
            mirror.expect_answers(question, SENDER, "/box");
            let panel = mirror.edit(SENDER, "/box").unwrap();
            panel.of_question(question).role(role.number());
            assert_eq!(may_announce(&mirror, object, showing), is_alert);
            assert_eq!(surely_announces(&mirror, object, showing), is_alert);
        }
    }
}
