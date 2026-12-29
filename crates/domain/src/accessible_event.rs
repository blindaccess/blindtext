//! What the applications tell about their objects, without how they tell it.

use crate::{ChangeText, FieldTable, ReferenceObject, State};

/// Something that happened to an object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AccessibleEvent<'a> {
    /// The object that tells it.
    pub source: ReferenceObject<'a>,
    /// The application did it by itself, and not because of the user.
    pub is_system: bool,
    pub what: Happening<'a>,
}

/// What happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Happening<'a> {
    /// Text came or went away. The places are as the application counts them.
    Text {
        change: ChangeText,
        start: i32,
        length: i32,
        text: EventText<'a>,
    },
    /// Some text looks in another way.
    TextFormat,
    /// Other text is selected.
    TextSelection,
    /// The cursor of the text is in this place.
    Caret(i32),
    State {
        state: State,
        is_on: bool,
    },
    Property(ObjectProperty, EventValue<'a>),
    /// Something that a table says of its cells.
    Table(FieldTable, EventValue<'a>),
    Child(ChildChange, Option<ReferenceObject<'a>>),
    /// Another object inside this one is the current one.
    ActiveDescendant(Option<ReferenceObject<'a>>),
    /// Other items of a list are chosen.
    ChosenItems,
    /// The user is in the link of this place.
    Link(i32),
    /// The application asks to say a text.
    Announcement {
        text: EventText<'a>,
        urgency: i32,
    },
    /// The old way of telling that an object got the focus.
    Focus,
    Window(WindowChange, EventText<'a>),
    Document(DocumentChange),
    /// What is drawn has moved, or is another thing.
    View,
    /// Something that the reader does not use.
    Other,
}

/// What an object says of itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjectProperty {
    Name,
    Description,
    Role,
    Parent,
    Value,
    Other,
}

/// What came with an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventValue<'a> {
    Text(EventText<'a>),
    Object(ReferenceObject<'a>),
    Nothing,
}

/// What happened to a child of an object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChildChange {
    Added,
    Removed,
    Other,
}

/// What happened to a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowChange {
    Created,
    Activated,
    Deactivated,
    Minimized,
    Restored,
    Closed,
    Destroyed,
}

impl WindowChange {
    /// Whether the window is not there any more for the user.
    #[must_use]
    pub const fn goes_away(self) -> bool {
        matches!(self, Self::Minimized | Self::Closed | Self::Destroyed)
    }

    /// Whether the user is not in the window any more.
    #[must_use]
    pub const fn leaves(self) -> bool {
        matches!(self, Self::Deactivated) || self.goes_away()
    }
}

/// How a page loads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocumentChange {
    Loaded,
    Reloaded,
    Stopped,
}

/// The text of an event. It is only looked at when somebody needs it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EventText<'a>(Option<&'a [u8]>);

impl<'a> EventText<'a> {
    /// A text as it came, or nothing if there was none.
    #[must_use]
    pub const fn new(bytes: Option<&'a [u8]>) -> Self {
        Self(bytes)
    }

    /// The text, if there was one and it can be read.
    #[must_use]
    pub fn read(self) -> Option<&'a str> {
        std::str::from_utf8(self.0?).ok()
    }
}

impl<'a> AccessibleEvent<'a> {
    /// Whether an object says that it got the focus.
    #[must_use]
    pub fn gains_focus(&self) -> bool {
        self.what == Happening::Focus || self.turns(State::Focused, true)
    }

    /// Whether a state of the object went on, or off.
    #[must_use]
    pub fn turns(&self, wanted: State, on: bool) -> bool {
        matches!(self.what, Happening::State { state, is_on } if state == wanted && is_on == on)
    }

    /// What was done to a text, by anybody.
    #[must_use]
    pub const fn change_of_text(&self) -> Option<ChangeText> {
        match self.what {
            Happening::Text { change, .. } => Some(change),
            _ => None,
        }
    }

    /// What was done to a text, unless the application did it by itself.
    #[must_use]
    pub const fn change_by_user(&self) -> Option<ChangeText> {
        if self.is_system {
            None
        } else {
            self.change_of_text()
        }
    }

    /// The text that came with the event.
    #[must_use]
    pub fn text(&self) -> Option<&'a str> {
        match self.what {
            Happening::Text { text, .. }
            | Happening::Announcement { text, .. }
            | Happening::Window(_, text)
            | Happening::Property(_, EventValue::Text(text))
            | Happening::Table(_, EventValue::Text(text)) => text.read(),
            _ => None,
        }
    }

    /// The change of a property of the object.
    #[must_use]
    pub const fn property(&self) -> Option<ObjectProperty> {
        match self.what {
            Happening::Property(property, _) => Some(property),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(what: Happening<'_>) -> AccessibleEvent<'_> {
        AccessibleEvent {
            source: ReferenceObject {
                sender: ":1.7",
                file_path: "/3",
            },
            is_system: false,
            what,
        }
    }

    // Both ways of telling the focus count, and losing it does not.
    #[test]
    fn the_focus_is_told_in_two_ways() {
        let state = |state, is_on| event(Happening::State { state, is_on });
        assert!(event(Happening::Focus).gains_focus());
        assert!(state(State::Focused, true).gains_focus());
        assert!(!state(State::Focused, false).gains_focus());
        assert!(!state(State::Picked, true).gains_focus());
    }

    // What the application does by itself is not a change of the user, and its text is still there.
    #[test]
    fn a_change_of_the_application_is_not_of_the_user() {
        let mut written = event(Happening::Text {
            change: ChangeText::Insertion,
            start: 0,
            length: 1,
            text: EventText::new(Some(b"a")),
        });
        assert_eq!(written.change_by_user(), Some(ChangeText::Insertion));
        written.is_system = true;
        assert_eq!(written.change_by_user(), None);
        assert_eq!(written.text(), Some("a"));
    }

    // A text that is not valid is as none.
    #[test]
    fn a_text_that_cannot_be_read_is_none() {
        assert_eq!(EventText::new(Some(&[0xFF])).read(), None);
        assert_eq!(EventText::default().read(), None);
    }
}
