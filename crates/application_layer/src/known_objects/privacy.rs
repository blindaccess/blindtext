//! Whether what an application tells of an object can be said, or may be a secret.

use accessible_mirror::{Mirror, navigation_target::in_password, option_flags};
use domain::{ObjectId, ReferenceObject, object_current};

/// Tells whether the texts of an object can be said, which needs a known public role.
#[must_use]
pub fn allows_provider_text(mirror: &Mirror, source: ReferenceObject<'_>) -> bool {
    mirror
        .id_of(source.sender, source.path)
        .and_then(|id| mirror.accessible_object(id))
        .is_some_and(|view| {
            object_current(view.states)
                && !view.obsolete(option_flags::OBSOLETE_ROLE)
                && !view.role.is_private()
                && !in_password(mirror, view.id)
        })
}

/// Tells whether an object that was public may be secret now. One that is gone cannot change any more.
#[must_use]
pub fn may_be_secret(mirror: &Mirror, object: ObjectId) -> bool {
    mirror.accessible_object(object).is_some_and(|view| {
        view.obsolete(option_flags::OBSOLETE_ROLE)
            || view.role.is_private()
            || in_password(mirror, object)
    })
}

/// Tells whether the mirror has the card of an object.
#[must_use]
pub fn is_known_object(mirror: &Mirror, source: ReferenceObject<'_>) -> bool {
    mirror
        .id_of(source.sender, source.path)
        .is_some_and(|id| mirror.accessible_object(id).is_some())
}

#[cfg(test)]
mod test_suite {
    use accessible_mirror::{
        interfaces::Interfaces,
        navigation_target::{Privacy, privacy_of},
        test_objects::{declare_old, mirror_with},
    };
    use domain::{Role, State, StateSet};

    use super::super::text_field::Field;
    use super::*;

    // A label that becomes something else may become a password, so its text is not taken.
    #[test]
    fn the_text_of_an_object_that_changes_is_not_taken() {
        let source = ReferenceObject {
            sender: ":1.7",
            path: "/label",
        };
        let mut mirror = mirror_with(source.sender, source.path, "", Role::Caption);
        assert!(allows_provider_text(&mirror, source));
        declare_old(&mut mirror, source.sender, source.path, "accessible-role");
        assert!(!allows_provider_text(&mirror, source));
    }

    // A page may nest more containers than the ones that are asked for a focus.
    #[test]
    fn a_password_far_above_is_still_a_password() {
        const SENDER: &str = ":1.7";
        for levels in [46, 47, 48, 90] {
            for (role, is_secret) in [(Role::FieldOfPassword, true), (Role::Panel, false)] {
                let mut mirror = mirror_with(SENDER, "/0", "", role);
                for level in 1..=levels {
                    let parent = format!("/{}", level - 1);
                    let mut object = mirror.edit(SENDER, &format!("/{level}")).unwrap();
                    object.index_card("", "", 0, Some((SENDER, &parent)));
                    object.role(Role::Panel.number());
                    object.states(StateSet::default());
                    object.interfaces(Interfaces::default());
                }
                let path = format!("/{levels}");
                let source = ReferenceObject {
                    sender: SENDER,
                    path: &path,
                };
                let deepest = mirror.id_of(SENDER, &path).unwrap();
                let expected = if is_secret {
                    Privacy::Private
                } else {
                    Privacy::Public
                };
                assert_eq!(privacy_of(&mirror, deepest), expected, "{levels}");
                assert_eq!(allows_provider_text(&mirror, source), !is_secret);
                assert_eq!(may_be_secret(&mirror, deepest), is_secret);
            }
        }
    }

    // What is typed in a text inside a password, or announced from there, is as secret as the password.
    #[test]
    fn an_object_inside_a_password_is_secret() {
        let source = ReferenceObject {
            sender: ":1.7",
            path: "/field/text",
        };
        for (parent, is_secret) in [(Role::FieldOfPassword, true), (Role::FieldOfText, false)] {
            let mut mirror = mirror_with(source.sender, "/field", "", parent);
            let mut states = StateSet::default();
            states.insert_item(State::Editable);
            let mut text = mirror.edit(source.sender, source.path).unwrap();
            text.index_card("", "", 0, Some((source.sender, "/field")));
            text.role(Role::TextContent.number());
            text.states(states);
            text.interfaces(Interfaces::default());
            let id = mirror.id_of(source.sender, source.path).unwrap();
            assert_eq!(allows_provider_text(&mirror, source), !is_secret);
            assert_eq!(may_be_secret(&mirror, id), is_secret);
            let field = Field::of_view(&mirror, mirror.accessible_object(id).as_ref());
            let expected = if is_secret {
                Field::Password
            } else {
                Field::Open
            };
            assert_eq!(field, expected);
        }
    }
}
