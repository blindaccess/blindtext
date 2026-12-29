//! Selects text events of the active web document.

use std::fmt::Write as _;

use domain::{ElectronApplication, LiveChange, ObjectId, Role, State, TextFixed, object_current};
use infrastructure_atspi::input_event::{AtspiEvent, ReferenceObject};
use infrastructure_atspi::live_region::{LiveAttributes, knows_live_attributes};
use infrastructure_atspi::mirror::{Mirror, ViewObject, table::option_flags};
use infrastructure_atspi::navigation_target::{Privacy, WebPlace, privacy_of, web_place};

use super::web_document;

pub(super) type Phrase = super::super::NoticeText;

const REFERENCE_BYTES: usize = 256;

/// The mark of an object inside a text.
pub(super) const EMBEDDED: char = '\u{fffc}';

/// Content indicated by a region event.
#[derive(Clone, Copy)]
pub(super) enum ChangedContent<'a> {
    /// The words, and where they are in the text of the emitter.
    Text(&'a str, i32),
    Child(ReferenceObject<'a>),
    /// The emitter itself appeared as an alert, the only sign that Firefox gives of it.
    Alert,
}

impl<'a> ChangedContent<'a> {
    // Selects the signals that may include a region's content.
    pub(super) fn from_event(event: &AtspiEvent<'a>) -> Option<(LiveChange, Self)> {
        if event.class_kind != "Object" {
            return None;
        }
        // Firefox and Chromium add `/system` to the details of changes made by the page.
        let detail = event.detail.split('/').next().unwrap_or_default();
        let (kind, content) = match (event.value_type, detail) {
            ("TextChanged", "insert") => (LiveChange::Text, Self::words(event)),
            ("TextChanged", "delete") => (LiveChange::Removal, Self::words(event)),
            ("ChildrenChanged", "add") => (LiveChange::Addition, Self::child(event)),
            ("ChildrenChanged", "remove") => (LiveChange::Removal, Self::child(event)),
            ("StateChanged", "showing") => (
                LiveChange::Addition,
                (event.data1 == 1).then_some(Self::Alert),
            ),
            _ => return None,
        };
        Some((kind, content?))
    }

    // Omit a slice with only embedded objects: each object has its own event.
    fn words(event: &AtspiEvent<'a>) -> Option<Self> {
        let text = event.text_of_value()?;
        text.contains(|letter: char| letter != EMBEDDED && !letter.is_whitespace())
            .then_some(Self::Text(text, event.data1))
    }

    // Take the object that was added or removed.
    fn child(event: &AtspiEvent<'a>) -> Option<Self> {
        event.reference_of_value().map(Self::Child)
    }
}

// Reject changes that already have a current, irrelevant live-region policy.
pub(super) fn may_announce(
    mirror: &Mirror,
    emitter: ReferenceObject<'_>,
    (kind, content): (LiveChange, ChangedContent<'_>),
) -> bool {
    let Some(view) = mirror
        .id_de(emitter.sender, emitter.file_path)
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

// Tell whether the policy of an object is known, and asks for this kind of change.
pub(super) fn surely_announces(
    mirror: &Mirror,
    emitter: ReferenceObject<'_>,
    change: (LiveChange, ChangedContent<'_>),
) -> bool {
    let view = mirror
        .id_de(emitter.sender, emitter.file_path)
        .and_then(|id| mirror.accessible_object(id));
    let is_known = |view: ViewObject<'_>| match change.1 {
        ChangedContent::Alert => !view.obsolete(option_flags::OBSOLETE_ROLE),
        ChangedContent::Text(..) | ChangedContent::Child(_) => knows_live_attributes(mirror, &view),
    };
    view.is_some_and(is_known) && may_announce(mirror, emitter, change)
}

// Identify the alert inside the VS Code diagnostic tooltip.
pub(super) fn is_marker_message(mirror: &Mirror, object: ObjectId) -> bool {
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

// Recognize the alternating status regions of VS Code.
pub(super) fn is_code_status(mirror: &Mirror, object: ObjectId) -> bool {
    has_class(mirror, object, "monaco-status") && is_code_application(mirror, object)
}

// Identify VS Code using the existing application root.
fn is_code_application(mirror: &Mirror, object: ObjectId) -> bool {
    let application = mirror
        .reference(object)
        .and_then(|(bus, _)| super::super::super::overview::name_application(mirror, bus));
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
pub(super) struct RegionChange {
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
    // Verifies that the source is in the active document.
    pub(super) fn new_item(
        mirror: &Mirror,
        document: ObjectId,
        emitter: ReferenceObject<'_>,
        kind: LiveChange,
        content: ChangedContent<'_>,
    ) -> Option<Self> {
        let source = permitted_source(mirror, document, emitter)?;
        let mut text = Phrase::new_item();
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

    // The inserted words without the marks of the objects among them.
    pub(super) fn words(&self) -> Option<Phrase> {
        let mut words = Phrase::new_item();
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
pub(super) struct UnresolvedChange {
    /// The page of the focus, unless nobody can tell it yet.
    pub document: Option<ObjectId>,
    emitter: Address,
    pub kind: LiveChange,
    child: Option<Address>,
    alert: bool,
    pub attempts: u8,
}

impl UnresolvedChange {
    // Queue references only until the role is known.
    pub(super) fn new_item(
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
            ChangedContent::Child(child) => Some(Address::from_reference(child)?),
        };
        Some(Self {
            document,
            emitter: Address::from_reference(emitter)?,
            kind,
            child,
            alert: matches!(content, ChangedContent::Alert),
            attempts: 0,
        })
    }

    // Returns the first reference the mirror does not yet have complete.
    pub(super) fn unknown(&self, mirror: &Mirror) -> Option<Address> {
        std::iter::once(&self.emitter)
            .chain(self.child.as_ref())
            .find(|address| {
                let reference = address.as_reference();
                !is_settled(mirror, reference) || self.alert && has_old_name(mirror, reference)
            })
            .copied()
    }

    // Applies the same checks as to an already known object.
    pub(super) fn validate(&self, mirror: &Mirror) -> Option<RegionChange> {
        // Read the current object only after validating its role and document.
        let target = self.child.as_ref().unwrap_or(&self.emitter);
        let content = if self.alert {
            ChangedContent::Alert
        } else {
            ChangedContent::Child(target.as_reference())
        };
        RegionChange::new_item(
            mirror,
            self.document?,
            self.emitter.as_reference(),
            self.kind,
            content,
        )
    }
}

// A known object has data in the mirror and not just its path.
pub(super) fn known(mirror: &Mirror, reference: ReferenceObject<'_>) -> bool {
    mirror
        .id_de(reference.sender, reference.file_path)
        .and_then(|id| mirror.accessible_object(id))
        .is_some()
}

// Tell whether the application said that what is known of an object is old.
pub(super) fn is_stale(mirror: &Mirror, object: ObjectId) -> bool {
    let view = mirror.accessible_object(object);
    view.is_some_and(|view| {
        view.states.includes(State::Stale) && !view.states.includes(State::Obsolete)
    })
}

// Tell whether nobody doubts what an object is, what is around it nor its way to the page.
pub(super) fn is_settled(mirror: &Mirror, reference: ReferenceObject<'_>) -> bool {
    let id = mirror.id_de(reference.sender, reference.file_path);
    let Some(view) = id.and_then(|id| mirror.accessible_object(id)) else {
        return false;
    };
    !view.obsolete(option_flags::OBSOLETE_ROLE)
        && !is_stale(mirror, view.id)
        && web_place(mirror, view.id) != WebPlace::Unknown
        && privacy_of(mirror, view.id) != Privacy::InDoubt
}

// The mirror may only have the name that an object had before, and an alert is said by its name.
pub(super) fn has_old_name(mirror: &Mirror, reference: ReferenceObject<'_>) -> bool {
    mirror
        .id_de(reference.sender, reference.file_path)
        .and_then(|id| mirror.accessible_object(id))
        .is_some_and(|view| view.obsolete(option_flags::OBSOLETE_NAME))
}

/// Own reference to an object, to query it without lending the mirror or the event.
#[derive(Clone, Copy)]
pub(in super::super) struct Address {
    sender: TextFixed<REFERENCE_BYTES>,
    path: TextFixed<REFERENCE_BYTES>,
}

impl Address {
    // Copies a mirror reference to issue the query without lending it.
    pub(super) fn of(mirror: &Mirror, object: ObjectId) -> Option<Self> {
        let (sender, file_path) = mirror.reference(object)?;
        Self::from_reference(ReferenceObject { sender, file_path })
    }

    // Copies a complete reference; a truncated one is not usable for querying.
    pub(in super::super) fn from_reference(reference: ReferenceObject<'_>) -> Option<Self> {
        let mut address = Self {
            sender: TextFixed::new_item(),
            path: TextFixed::new_item(),
        };
        address.sender.write_str(reference.sender).ok()?;
        address.path.write_str(reference.file_path).ok()?;
        (!address.sender.trimmed() && !address.path.trimmed()).then_some(address)
    }

    // Lends the original reference to the AT-SPI service.
    pub(in super::super) fn as_reference(&self) -> ReferenceObject<'_> {
        ReferenceObject {
            sender: self.sender.as_str(),
            file_path: self.path.as_str(),
        }
    }
}

// Checks current role, origin and scope before retaining text from an event.
pub(super) fn permitted_source(
    mirror: &Mirror,
    document: ObjectId,
    reference: ReferenceObject<'_>,
) -> Option<ObjectId> {
    let id = mirror.id_de(reference.sender, reference.file_path)?;
    let is_public = is_known_public(mirror, reference);
    (is_public && web_document(mirror, id) == Some(document)).then_some(id)
}

// Tells whether the words of an object can be kept, wherever it is.
pub(super) fn is_known_public(mirror: &Mirror, reference: ReferenceObject<'_>) -> bool {
    mirror
        .id_de(reference.sender, reference.file_path)
        .and_then(|id| mirror.accessible_object(id).map(|view| (id, view)))
        .is_some_and(|(id, view)| allows_text(view) && privacy_of(mirror, id) == Privacy::Public)
}

// Excludes password fields, editors and objects of unknown role.
pub(super) fn allows_text(view: ViewObject<'_>) -> bool {
    object_current(view.states)
        && !view.obsolete(option_flags::OBSOLETE_ROLE)
        && !view.role.is_private()
        && !view.states.includes(State::Editable)
}

#[cfg(test)]
mod tests {
    use super::super::super::super::test_events::{declare_old, web_page};
    use super::*;
    use domain::StateSet;
    use infrastructure_atspi::mirror::LimitsMirror;
    use infrastructure_atspi::mirror::interfaces::Interfaces;

    // Resolve a synthetic edit only after the provider reports its role.
    #[test]
    fn uncached_password_edits_are_rejected() {
        let mut mirror = Mirror::new_item(LimitsMirror {
            applications: 1,
            objects_per_application: 8,
            bytes_arena: 4096,
        })
        .unwrap();
        let sender = ":1.7";
        mirror.register_application(sender).unwrap();
        let emitter = ReferenceObject {
            sender,
            file_path: "/field",
        };
        let mut states = StateSet::default();
        states.insert_item(State::VisibleInScreen);
        {
            let mut page = mirror.edit(sender, "/page").unwrap();
            page.index_card("", "", 0, Some((sender, "/window")));
            page.role(Role::DocumentWeb.input_value());
            page.states(states);
            page.interfaces(Interfaces::default());
        }
        let document = mirror.id_de(sender, "/page").unwrap();
        let edit = |kind| {
            let content = ChangedContent::Text("synthetic", 0);
            UnresolvedChange::new_item((sender, Some(document)), emitter, kind, content)
        };
        assert!(edit(LiveChange::Removal).is_none());
        let pending = edit(LiveChange::Text).unwrap();
        assert!(pending.unknown(&mirror).is_some());
        {
            let mut field = mirror.edit(sender, emitter.file_path).unwrap();
            field.index_card("", "", 0, Some((sender, "/page")));
            field.role(Role::FieldOfPassword.input_value());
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
        let mirror = web_page(":1.7", "/page", &["/message"]);
        let document = mirror.id_de(":1.7", "/page").unwrap();
        let emitter = ReferenceObject {
            sender: ":1.7",
            file_path: "/message",
        };
        let change = |text, start| {
            let content = ChangedContent::Text(text, start);
            RegionChange::new_item(&mirror, document, emitter, LiveChange::Text, content).unwrap()
        };
        let mixed = change("Payment failed \u{fffc} try again\u{fffc}", 0);
        assert_eq!(mixed.words().unwrap().as_str(), "Payment failed try again");
        assert!(mixed.from_start && !change("more", 12).from_start);
        assert!(change("\u{fffc}", 0).words().is_none());
    }

    // An alert that appears again may have another name, so the one from before is not said.
    #[test]
    fn an_alert_with_an_old_name_is_asked_again() {
        let mut mirror = web_page(":1.7", "/page", &["/alert"]);
        {
            let mut alert = mirror.edit(":1.7", "/alert").unwrap();
            alert.index_card("Saved", "", 0, Some((":1.7", "/page")));
            alert.role(Role::Alert.input_value());
        }
        let document = mirror.id_de(":1.7", "/page").unwrap();
        let emitter = ReferenceObject {
            sender: ":1.7",
            file_path: "/alert",
        };
        let is_unknown = |mirror: &Mirror, content| {
            let page = (":1.7", Some(document));
            UnresolvedChange::new_item(page, emitter, LiveChange::Addition, content)
                .unwrap()
                .unknown(mirror)
                .is_some()
        };
        assert!(!is_unknown(&mirror, ChangedContent::Alert));
        declare_old(&mut mirror, ":1.7", "/alert", "accessible-name");
        assert!(is_unknown(&mirror, ChangedContent::Alert));
        // a change that brings its own text does not need the name
        assert!(!is_unknown(&mirror, ChangedContent::Text("Saved", 0)));
    }

    // Firefox tells of an alert once, when its role may still be the one of the panel that it was.
    #[test]
    fn an_alert_with_an_old_role_is_asked_first() {
        let object = ReferenceObject {
            sender: ":1.7",
            file_path: "/box",
        };
        let showing = (LiveChange::Addition, ChangedContent::Alert);
        let mut mirror = web_page(":1.7", "/page", &["/box"]);
        assert!(!may_announce(&mirror, object, showing));
        declare_old(&mut mirror, ":1.7", "/box", "accessible-role");
        assert!(may_announce(&mirror, object, showing));
        assert!(!surely_announces(&mirror, object, showing) && !is_settled(&mirror, object));
        for (role, is_alert) in [(Role::Alert, true), (Role::Panel, false)] {
            let question = mirror.new_question();
            mirror.expect_answers(question, ":1.7", "/box");
            let panel = mirror.edit(":1.7", "/box").unwrap();
            panel.of_question(question).role(role.input_value());
            assert_eq!(may_announce(&mirror, object, showing), is_alert);
            assert_eq!(surely_announces(&mirror, object, showing), is_alert);
        }
    }

    // No event tells that a paragraph is up to date again, so it is asked before its changes are left.
    #[test]
    fn a_stale_object_is_asked_again() {
        let object = |file_path| ReferenceObject {
            sender: ":1.7",
            file_path,
        };
        let mut mirror = web_page(":1.7", "/page", &["/old", "/other"]);
        let document = mirror.id_de(":1.7", "/page").unwrap();
        let mut states = StateSet::default();
        states.insert_item(State::Stale);
        mirror.edit(":1.7", "/old").unwrap().states(states);
        assert!(!is_settled(&mirror, object("/old")) && is_settled(&mirror, object("/other")));
        assert!(permitted_source(&mirror, document, object("/old")).is_none());
        mirror
            .edit(":1.7", "/old")
            .unwrap()
            .states(StateSet::default());
        assert!(is_settled(&mirror, object("/old")));
        assert!(permitted_source(&mirror, document, object("/old")).is_some());
    }

    // Nothing is read from an object that may be a password or be in another page until it is asked
    // again, and never from one inside a password.
    #[test]
    fn a_doubt_around_an_object_is_asked_first() {
        let object = |file_path| ReferenceObject {
            sender: ":1.7",
            file_path,
        };
        for property in ["accessible-role", "accessible-parent"] {
            let mut mirror = web_page(":1.7", "/page", &["/box", "/text"]);
            {
                let mut text = mirror.edit(":1.7", "/text").unwrap();
                text.index_card("", "", 0, Some((":1.7", "/box")));
            }
            let document = mirror.id_de(":1.7", "/page").unwrap();
            assert!(is_settled(&mirror, object("/text")));
            for path in ["/text", "/box"] {
                let mut mirror = web_page(":1.7", "/page", &["/box", "/text"]);
                {
                    let mut text = mirror.edit(":1.7", "/text").unwrap();
                    text.index_card("", "", 0, Some((":1.7", "/box")));
                }
                declare_old(&mut mirror, ":1.7", path, property);
                assert!(!is_settled(&mirror, object("/text")), "{path} {property}");
            }
            let mut parent = mirror.edit(":1.7", "/box").unwrap();
            parent.role(Role::FieldOfPassword.input_value());
            assert!(is_settled(&mirror, object("/text")));
            assert!(permitted_source(&mirror, document, object("/text")).is_none());
        }
    }
}
