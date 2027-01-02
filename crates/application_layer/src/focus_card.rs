//! What was said of the focus, to say only what is new when its data change.

use std::fmt::{self, Write as _};

use accessible_mirror::{MAXIMUM_TEXT, Mirror, ViewObject, option_flags};
use domain::{ObjectId, ObjectProperty, Role, TextFixed, object_current};
use messages::{
    language::SessionLanguage,
    speak_focus::{write_context_changed, write_focus},
};

/// Every data of a card.
pub const WHOLE_CARD: u16 = option_flags::OBSOLETE_NAME
    | option_flags::OBSOLETE_DESCRIPTION
    | option_flags::OBSOLETE_ROLE
    | option_flags::OBSOLETE_PARENT;

/// The data of the focus that changed and have not been said.
#[derive(Clone, Copy, Debug)]
pub struct CardChange {
    pub object: ObjectId,
    /// The marks of the mirror for each data.
    pub fields: u16,
    /// The application was already asked for the new data.
    pub questions: u8,
}

/// The name, the description, the role and the place that were said of the focus.
#[derive(Debug)]
pub struct SaidCard {
    object: Option<ObjectId>,
    object_name: TextFixed<MAXIMUM_TEXT>,
    details: TextFixed<MAXIMUM_TEXT>,
    role: Role,
    parent_node: Option<ObjectId>,
}

impl Default for SaidCard {
    // Nothing was said yet.
    fn default() -> Self {
        Self {
            object: None,
            object_name: TextFixed::new(),
            details: TextFixed::new(),
            role: Role::Invalid,
            parent_node: None,
        }
    }
}

impl SaidCard {
    /// Tells whether this is what was said of an object.
    #[must_use]
    pub fn is_of(&self, object: Option<ObjectId>) -> bool {
        self.object == object
    }

    /// Tells whether the object has a name by now that is not the one that was said.
    #[must_use]
    pub fn is_renamed(&self, view: &ViewObject<'_>) -> bool {
        let said = self.object_name.as_str();
        self.is_of(Some(view.id))
            && is_new(view, WHOLE_CARD, option_flags::OBSOLETE_NAME)
            && view.object_name.unwrap_or_default() != said
    }

    /// Remembers what the mirror has of these data, except what may be old.
    pub fn remember(&mut self, view: &ViewObject<'_>, data_fields: u16) {
        self.object = Some(view.id);
        if is_new(view, data_fields, option_flags::OBSOLETE_NAME) {
            self.object_name.clear();
            let _ = self
                .object_name
                .write_str(view.object_name.unwrap_or_default());
        }
        if is_new(view, data_fields, option_flags::OBSOLETE_DESCRIPTION) {
            self.details.clear();
            let _ = self.details.write_str(view.details.unwrap_or_default());
        }
        if is_new(view, data_fields, option_flags::OBSOLETE_ROLE) {
            self.role = view.role;
        }
        if is_new(view, data_fields, option_flags::OBSOLETE_PARENT) {
            self.parent_node = view.parent_node;
        }
    }

    /// Writes what is new in the focus.
    ///
    /// # Errors
    ///
    /// If the phrase cannot be written.
    pub fn write_news(
        &self,
        change: CardChange,
        mirror: &Mirror,
        view: &ViewObject<'_>,
        phrase: &mut impl fmt::Write,
        language: SessionLanguage,
    ) -> fmt::Result {
        let data_fields = change.fields;
        let identity = self.write_identity(view, data_fields, phrase, language)?;
        let details = self.description_new(view, data_fields);
        if let Some(details) = details {
            if identity {
                phrase.write_str(", ")?;
            }
            phrase.write_str(details)?;
        }
        if let Some(parent_node) = self.parent_new(mirror, view, data_fields) {
            write_context_changed(
                phrase,
                &parent_node.as_domain(),
                identity || details.is_some(),
                language,
            )?;
        }
        Ok(())
    }

    // Write the name and the role, if one of them is new.
    fn write_identity(
        &self,
        view: &ViewObject<'_>,
        data_fields: u16,
        phrase: &mut impl fmt::Write,
        language: SessionLanguage,
    ) -> Result<bool, fmt::Error> {
        let object_name = view.object_name.filter(|object_name| {
            is_new(view, data_fields, option_flags::OBSOLETE_NAME)
                && *object_name != self.object_name.as_str()
                && !object_name.is_empty()
        });
        let role =
            if is_new(view, data_fields, option_flags::OBSOLETE_ROLE) && view.role != self.role {
                view.role
            } else {
                Role::Invalid
            };
        write_focus(phrase, object_name, role, language)?;
        Ok(object_name.is_some() || role != Role::Invalid)
    }

    // The description, if it is new and does not repeat the name.
    fn description_new<'a>(&self, view: &ViewObject<'a>, data_fields: u16) -> Option<&'a str> {
        view.details.filter(|details| {
            is_new(view, data_fields, option_flags::OBSOLETE_DESCRIPTION)
                && *details != self.details.as_str()
                && Some(*details) != view.object_name
                && !details.is_empty()
        })
    }

    // The object that holds the focus now, if it is another one.
    fn parent_new<'a>(
        &self,
        mirror: &'a Mirror,
        view: &ViewObject<'_>,
        data_fields: u16,
    ) -> Option<ViewObject<'a>> {
        if !is_new(view, data_fields, option_flags::OBSOLETE_PARENT)
            || view.parent_node == self.parent_node
        {
            return None;
        }
        mirror
            .accessible_object(view.parent_node?)
            .filter(|parent_node| object_current(parent_node.states))
    }
}

// Tell whether a data is among the ones that changed, and the mirror has the new one.
fn is_new(view: &ViewObject<'_>, data_fields: u16, flag: u16) -> bool {
    data_fields & flag != 0 && !view.obsolete(flag)
}

/// Tells whether the application has to be asked for the data that changed.
#[must_use]
pub fn needs_answer(mirror: &Mirror, view: &ViewObject<'_>, data_fields: u16) -> bool {
    let parent_missing = data_fields & option_flags::OBSOLETE_PARENT != 0
        && view.parent_node.is_some_and(|parent_node| {
            mirror
                .accessible_object(parent_node)
                .is_none_or(|parent_node| {
                    parent_node.obsolete(option_flags::OBSOLETE_NAME | option_flags::OBSOLETE_ROLE)
                })
        });
    view.obsolete(data_fields) || parent_missing
}

/// The mark of the mirror for a property.
#[must_use]
pub const fn field_of(property: ObjectProperty) -> u16 {
    match property {
        ObjectProperty::Name => option_flags::OBSOLETE_NAME,
        ObjectProperty::Description => option_flags::OBSOLETE_DESCRIPTION,
        ObjectProperty::Role => option_flags::OBSOLETE_ROLE,
        ObjectProperty::Parent => option_flags::OBSOLETE_PARENT,
        ObjectProperty::Value | ObjectProperty::Other => 0,
    }
}

#[cfg(test)]
mod test_suite {
    use accessible_mirror::test_objects::{declare_old, mirror_with};

    use super::*;

    const SENDER: &str = ":1.7";
    const PATH: &str = "/button";

    // Say what is new of the only object, and remember it.
    fn news(card: &mut SaidCard, mirror: &Mirror, fields: u16) -> String {
        let object = mirror.id_of(SENDER, PATH).unwrap();
        let view = mirror.accessible_object(object).unwrap();
        let change = CardChange {
            object,
            fields,
            questions: 0,
        };
        let mut phrase = String::new();
        card.write_news(change, mirror, &view, &mut phrase, SessionLanguage::English)
            .unwrap();
        card.remember(&view, fields);
        phrase
    }

    // Only the data that changed is said, and not again.
    #[test]
    fn only_what_is_new_is_said() {
        let mut mirror = mirror_with(SENDER, PATH, "Play", Role::ControlButton);
        let object = mirror.id_of(SENDER, PATH);
        let mut card = SaidCard::default();
        assert!(!card.is_of(object));
        card.remember(
            &mirror.accessible_object(object.unwrap()).unwrap(),
            WHOLE_CARD,
        );
        assert!(card.is_of(object));
        let name = field_of(ObjectProperty::Name);
        assert_eq!(news(&mut card, &mirror, WHOLE_CARD), "");
        let mut button = mirror.edit(SENDER, PATH).unwrap();
        button.index_card("Pause", "", 0, Some((SENDER, "/parent")));
        assert_eq!(news(&mut card, &mirror, field_of(ObjectProperty::Role)), "");
        assert_eq!(news(&mut card, &mirror, name), "Pause");
        assert_eq!(news(&mut card, &mirror, name), "");
    }

    // A page can change the name of a button while its focus is said: the new one is still news, and
    // one that may be old is not.
    #[test]
    fn a_name_that_changed_since_it_was_said_is_known() {
        let mut mirror = mirror_with(SENDER, PATH, "Result", Role::ControlButton);
        let object = mirror.id_of(SENDER, PATH).unwrap();
        let mut card = SaidCard::default();
        assert!(!card.is_renamed(&mirror.accessible_object(object).unwrap()));
        card.remember(&mirror.accessible_object(object).unwrap(), WHOLE_CARD);
        assert!(!card.is_renamed(&mirror.accessible_object(object).unwrap()));
        let mut button = mirror.edit(SENDER, PATH).unwrap();
        button.index_card("Three found", "", 0, Some((SENDER, "/parent")));
        let view = mirror.accessible_object(object).unwrap();
        assert!(card.is_renamed(&view));
        let name = field_of(ObjectProperty::Name);
        // another one of the same button, which still has the name of before
        let mut waiting = SaidCard::default();
        waiting.remember(
            &mirror_with(SENDER, PATH, "Result", Role::ControlButton)
                .accessible_object(object)
                .unwrap(),
            WHOLE_CARD,
        );
        card.remember(&view, WHOLE_CARD & !name);
        assert_eq!(news(&mut card, &mirror, name), "Three found");
        assert!(waiting.is_renamed(&mirror.accessible_object(object).unwrap()));
        declare_old(&mut mirror, SENDER, PATH, "accessible-name");
        assert!(!waiting.is_renamed(&mirror.accessible_object(object).unwrap()));
    }

    // A name that may be old is asked first, and it is not taken for the new one.
    #[test]
    fn old_data_are_asked_and_not_said() {
        let mut mirror = mirror_with(SENDER, PATH, "Play", Role::ControlButton);
        let name = field_of(ObjectProperty::Name);
        declare_old(&mut mirror, SENDER, PATH, "accessible-name");
        let object = mirror.id_of(SENDER, PATH).unwrap();
        let view = mirror.accessible_object(object).unwrap();
        assert!(needs_answer(&mirror, &view, name));
        assert!(!needs_answer(
            &mirror,
            &view,
            field_of(ObjectProperty::Role)
        ));
        assert_eq!(news(&mut SaidCard::default(), &mirror, name), "");
    }
}
