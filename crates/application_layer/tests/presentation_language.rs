//! The words of each language, by the profile of the user.
#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used)]

use domain::{
    GroupPosition, Language, NumberStyle, PresentationData, Profile, PunctuationLevel, Role, State,
    StyleUppercase, Verbosity,
};
use messages::MessageCatalog;

fn user_profile(language: &str) -> Profile<'_> {
    Profile {
        object_name: "pruebas",
        language: Language::new(language).unwrap(),
        verbosity: Verbosity::Brief,
        level_score: PunctuationLevel::NothingSelected,
        style_uppercase: StyleUppercase::Nothing,
        style_numbers: NumberStyle::Words,
    }
}

#[test]
fn profile_catalog_preserves_regional_label_and_matches_by_role() {
    let regional = user_profile("es-AR");
    let catalog = MessageCatalog::from_profile(regional).unwrap();
    assert_eq!(catalog.language(), regional.language);
    assert_eq!(catalog.language().accessible_label(), "es-AR");
    assert_eq!(catalog.role(Role::ControlButton), "botón");
    assert_eq!(
        catalog
            .data_for_role(
                PresentationData::State(State::Marked),
                Role::CheckboxOfVerification
            )
            .unwrap()
            .to_string(),
        "marcada"
    );
    assert!(MessageCatalog::from_profile(user_profile("fr-FR")).is_none());
    let item_position = GroupPosition::from_index(2, 10).unwrap();
    assert_eq!(
        catalog
            .data_record(PresentationData::Position(item_position))
            .unwrap()
            .to_string(),
        "tres de diez"
    );
}

#[test]
fn english_catalog_localizes_roles_states_and_positions() {
    let catalog = MessageCatalog::from_profile(user_profile("en-US")).unwrap();
    assert_eq!(catalog.language().accessible_label(), "en-US");
    assert_eq!(catalog.role(Role::CheckboxOfVerification), "checkbox");
    assert_eq!(catalog.current_status(State::Marked), Some("checked"));
    assert_eq!(catalog.current_status(State::Focused), None);
    assert_eq!(
        catalog
            .data_for_role(
                PresentationData::StateAbsent(State::Marked),
                Role::CheckboxOfVerification
            )
            .unwrap()
            .to_string(),
        "not checked"
    );
    let position = GroupPosition::from_index(2, 10).unwrap();
    assert_eq!(
        catalog
            .data_record(PresentationData::Position(position))
            .unwrap()
            .to_string(),
        "3 of 10"
    );
}
