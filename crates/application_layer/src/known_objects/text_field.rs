//! Whether the text of an object can be read, and whether what is typed in it can be said.

use accessible_mirror::{
    Mirror, ViewObject,
    interfaces::{Interface, Interfaces},
    navigation_target::in_password,
    option_flags,
};
use domain::{AccessibleObject, EchoMode, Role, State, object_current};

use crate::navigation_keys::MASK_CONTROL;

/// the focused object as the mirror sees it. the size of the position group comes from the number
/// of children the mirror knows of the parent.
#[must_use]
pub fn current_object<'a>(
    mirror: &'a Mirror,
    bus: &str,
    file_path: &str,
) -> Option<AccessibleObject<'a>> {
    let view = mirror
        .id_of(bus, file_path)
        .and_then(|id| mirror.accessible_object(id))?;
    if !object_current(view.states)
        || (view.states.includes(State::Transient) && view.obsolete(option_flags::OBSOLETE_STATES))
    {
        return None;
    }
    let mut accessible_object = view.as_domain();
    accessible_object.size_of_group = view
        .parent_node
        .and_then(|id| mirror.accessible_object(id))
        .and_then(|parent_node| parent_node.amount_children);
    Some(accessible_object)
}

/// Tells whether the text of an object can be read: what can be written, and also what can only be selected.
#[must_use]
pub fn allows_reading(mirror: &Mirror, bus: &str, file_path: &str) -> bool {
    let Some(accessible_object) = current_object(mirror, bus, file_path) else {
        return false;
    };
    if in_password(mirror, accessible_object.id) {
        return false;
    }
    if allows_echo(accessible_object) {
        return true;
    }
    mirror
        .accessible_object(accessible_object.id)
        .is_some_and(|view| {
            !view.obsolete(option_flags::OBSOLETE_STATES | option_flags::OBSOLETE_INTERFACES)
                && allows_reading_selectable(accessible_object, view.interfaces)
        })
}

// Tell whether an object that nobody can write has a text that can be selected.
fn allows_reading_selectable(
    accessible_object: AccessibleObject<'_>,
    interfaces: Interfaces,
) -> bool {
    !accessible_object.role.is_private()
        && accessible_object.states.includes(State::TextSelectable)
        && interfaces.has(Interface::Text)
}

/// the character spoken in a key's echo: the one it has that is not a control character. arrows,
/// Tab, Escape, Home, End, F1 to F12 and the modifiers produce none, so they do not echo. Enter
/// only counts for word and sentence echo, because it ends the last one.
#[must_use]
pub fn character_of_echo(
    character: Option<char>,
    current_status: u32,
    mode: EchoMode,
) -> Option<char> {
    let character = character.filter(|_| current_status & MASK_CONTROL == 0)?;
    match character {
        '\r' | '\n' if matches!(mode, EchoMode::Word | EchoMode::Sentence) => Some('\n'),
        character => (!character.is_control()).then_some(character),
    }
}

/// Whether what is typed here can be said: any editable object with a known role, also the body
/// of a mail or an address bar, but never a password. A terminal says its own output.
#[must_use]
pub fn allows_echo(accessible_object: AccessibleObject<'_>) -> bool {
    !accessible_object.role.is_private()
        && accessible_object.role != Role::Terminal
        && accessible_object.states.includes(State::Editable)
}

/// Whether the letters of the focus can be said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    /// Editable, with a known public role.
    Open,
    /// The reader still asks what it is.
    Unknown,
    /// Known and public, but nothing is written in it.
    Elsewhere,
    /// Its letters are never kept: a terminal, or something that may be secret.
    Closed,
    Password,
}

impl Field {
    /// Reads what the mirror has of the focus and of what it is in.
    #[must_use]
    pub fn of_view(mirror: &Mirror, view: Option<&ViewObject<'_>>) -> Self {
        let Some(view) = view else {
            return Self::Unknown;
        };
        if in_password(mirror, view.id) {
            return Self::Password;
        }
        let object = view.as_domain();
        match object.role {
            Role::Invalid => Self::Unknown,
            Role::Terminal => Self::Closed,
            role if role.is_private() || !object_current(view.states) => Self::Closed,
            _ if allows_echo(object) => Self::Open,
            _ => Self::Elsewhere,
        }
    }

    /// Whether its keys can wait for their letter. One typed elsewhere may be for a field that the
    /// application is still opening.
    #[must_use]
    pub const fn keeps_key(self) -> bool {
        matches!(self, Self::Open | Self::Unknown | Self::Elsewhere)
    }

    /// Whether its keys may write in the next focus: only where nothing could be secret.
    #[must_use]
    pub const fn lets_key_travel(self) -> bool {
        matches!(self, Self::Open | Self::Elsewhere)
    }

    /// Whether what is written in it is kept, at least until the reader knows it.
    #[must_use]
    pub const fn keeps_insertion(self) -> bool {
        matches!(self, Self::Open | Self::Unknown)
    }
}

#[cfg(test)]
mod test_suite {
    use domain::{Attributes, ObjectId, StateSet};

    use super::*;

    #[test]
    fn nonwriting_keys_do_not_echo_characters() {
        // arrows, Tab, Escape, End and Home carry no character; F1 neither
        let echo = |character| character_of_echo(character, 0, EchoMode::ConfirmedItem);
        assert_eq!(echo(None), None);
        // Enter in a single-line field
        assert_eq!(echo(Some('\r')), None);
        assert_eq!(echo(Some('\u{1b}')), None);
        assert_eq!(echo(Some('\u{7f}')), None);
        assert_eq!(echo(Some('a')), Some('a'));
        assert_eq!(echo(Some(' ')), Some(' '));
        assert_eq!(echo(Some('ñ')), Some('ñ'));
    }

    #[test]
    fn single_letter_control_is_not_queued_as_typed_text() {
        let echo = |character, state| character_of_echo(Some(character), state, EchoMode::Word);
        assert_eq!(echo('l', MASK_CONTROL), None);
        assert_eq!(echo('x', 0), Some('x'));
        assert_eq!(echo('X', 1), Some('X'));
    }

    // Enter ends the last word of a line, but an Escape writes nothing.
    #[test]
    fn enter_ends_a_word_and_a_sentence() {
        for mode in [EchoMode::Word, EchoMode::Sentence] {
            assert_eq!(character_of_echo(Some('\r'), 0, mode), Some('\n'));
            assert_eq!(character_of_echo(Some('\u{1b}'), 0, mode), None);
        }
    }

    fn accessible_object(role: Role, states: &[State]) -> AccessibleObject<'static> {
        let mut item_set = StateSet::default();
        for current_status in states {
            item_set.insert_item(*current_status);
        }
        AccessibleObject {
            id: ObjectId::new(1).unwrap(),
            role,
            states: item_set,
            object_name: None,
            details: None,
            parent_node: None,
            amount_children: Some(0),
            size_of_group: None,
            index_in_parent: None,
            attributes: Attributes::default(),
        }
    }

    #[test]
    fn selectable_text_can_be_read_without_enabling_echo() {
        let mut interfaces = Interfaces::default();
        interfaces.add(Interface::Text);
        let selection = [State::TextSelectable];
        let accessible_label = accessible_object(Role::Caption, &selection);
        assert!(allows_reading_selectable(accessible_label, interfaces));
        assert!(!allows_echo(accessible_label));
        assert!(!allows_reading_selectable(
            accessible_label,
            Interfaces::default()
        ));
        assert!(!allows_reading_selectable(
            accessible_object(Role::Caption, &[]),
            interfaces
        ));
        assert!(!allows_reading_selectable(
            accessible_object(Role::FieldOfPassword, &selection),
            interfaces,
        ));
    }

    #[test]
    fn password_field_never_echoes() {
        assert!(!allows_echo(accessible_object(
            Role::FieldOfPassword,
            &[State::Editable]
        )));
    }

    #[test]
    fn any_editable_object_echoes_what_is_typed() {
        for role in [
            Role::TextContent,
            Role::FieldOfText,
            Role::DocumentOfText,
            Role::DocumentWeb,
            Role::FrameCombined,
        ] {
            assert!(
                allows_echo(accessible_object(role, &[State::Editable])),
                "{role:?}"
            );
        }
        assert!(!allows_echo(accessible_object(Role::FieldOfText, &[])));
        for role in [Role::Terminal, Role::Unknown, Role::Invalid] {
            assert!(!allows_echo(accessible_object(role, &[State::Editable])));
        }
    }

    #[test]
    fn paragraph_echo_is_allowed_only_when_editable() {
        assert!(allows_echo(accessible_object(
            Role::Paragraph,
            &[State::Editable]
        )));
        assert!(!allows_echo(accessible_object(Role::Paragraph, &[])));
    }
}
