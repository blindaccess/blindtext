//! catalog selection in the real flow before producing effects.
#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used)]

mod common;

use application_layer::*;
use common::*;
use domain::{GroupPosition, PresentationData, Role, State};
use messages::MessageCatalog;

#[test]
fn profile_catalog_preserves_regional_label_and_matches_by_role() {
    let user_profile = user_profile("es-AR");
    let catalog = MessageCatalog::from_profile(user_profile).unwrap();
    assert_eq!(catalog.language(), user_profile.language);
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
    assert!(MessageCatalog::from_profile(common::user_profile("fr-FR")).is_none());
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
fn unavailable_language_rejects_setup_without_focus_or_window_effects() {
    let source_object = DoubleSource {
        objects: &[],
        fail_operation: true,
    };
    let mut voice = DoubleSpeech::default();
    let mut audio = DoubleAudio::default();
    let change_event = ChangePresentation {
        user_profile: user_profile("fr-FR"),
        ..change_event(Some(id(1)))
    };
    let mut navigation_target = PresentFocusChange::default();
    let mut pane = PresentWindowChange::default();
    assert_eq!(
        navigation_target.execute(
            &source_object,
            &mut voice,
            &mut audio,
            change_event,
            &mut []
        ),
        Err(PresentationError::LanguageNoAvailable)
    );
    assert_eq!(
        pane.execute(
            &source_object,
            &mut voice,
            &mut audio,
            change_event,
            &mut []
        ),
        Err(PresentationError::LanguageNoAvailable)
    );
    assert_eq!(
        (voice.beginnings, voice.cancellations, audio.cuts),
        (0, 0, 0)
    );
    assert_eq!(
        (navigation_target.last_entry(), pane.last_entry()),
        (None, None)
    );
}

#[test]
fn same_id_does_not_hide_unavailable_language_or_change_confirmed_presentation() {
    let objects = [accessible_object(id(1), "guardar", Role::ControlButton)];
    let source_object = DoubleSource {
        objects: &objects,
        fail_operation: false,
    };
    let mut voice = DoubleSpeech::default();
    let mut audio = DoubleAudio::default();
    let mut use_case = PresentFocusChange::default();
    let mut space = [0; 64];
    use_case
        .execute(
            &source_object,
            &mut voice,
            &mut audio,
            change_event(Some(id(1))),
            &mut space,
        )
        .unwrap();
    let without_catalog = ChangePresentation {
        user_profile: user_profile("fr"),
        ..change_event(Some(id(1)))
    };
    assert_eq!(
        use_case.execute(
            &source_object,
            &mut voice,
            &mut audio,
            without_catalog,
            &mut []
        ),
        Err(PresentationError::LanguageNoAvailable)
    );
    assert_eq!(use_case.last_entry(), Some(id(1)));
    assert_eq!(
        (voice.beginnings, voice.cancellations, audio.cuts),
        (1, 1, 1)
    );
    assert_eq!(
        use_case.execute(
            &source_object,
            &mut voice,
            &mut audio,
            change_event(Some(id(1))),
            &mut []
        ),
        Ok(ResultPresentation::WithoutChange)
    );
}

#[test]
fn focus_loss_with_unavailable_language_cuts_without_querying_source_or_catalog() {
    let source_object = DoubleSource {
        objects: &[],
        fail_operation: true,
    };
    let mut voice = DoubleSpeech::default();
    let mut audio = DoubleAudio::default();
    let mut use_case = PresentFocusChange::default();
    let without_catalog = ChangePresentation {
        user_profile: user_profile("fr"),
        ..change_event(None)
    };
    assert_eq!(
        use_case.execute(
            &source_object,
            &mut voice,
            &mut audio,
            without_catalog,
            &mut []
        ),
        Ok(ResultPresentation::Clear)
    );
    assert_eq!(
        (voice.beginnings, voice.cancellations, audio.cuts),
        (0, 1, 1)
    );
    assert_eq!(use_case.last_entry(), None);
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

#[test]
fn focus_and_window_use_the_requested_language() {
    let objects = [accessible_object(id(1), "Save", Role::ControlButton)];
    let source = DoubleSource {
        objects: &objects,
        fail_operation: false,
    };
    let mut speech = DoubleSpeech::default();
    let mut audio = DoubleAudio::default();
    let mut focus = PresentFocusChange::default();
    let mut window = PresentWindowChange::default();
    let mut buffer = [0; 256];
    focus
        .execute(
            &source,
            &mut speech,
            &mut audio,
            change_event(Some(id(1))),
            &mut buffer,
        )
        .unwrap();
    assert_eq!(speech.announcement(), "Save botón no disponible");

    let english = ChangePresentation {
        user_profile: user_profile("en-GB"),
        ..change_event(Some(id(1)))
    };
    assert_eq!(
        focus.execute(&source, &mut speech, &mut audio, english, &mut buffer),
        Ok(ResultPresentation::Presented)
    );
    assert_eq!(speech.announcement(), "Save button unavailable");
    assert_eq!(
        focus.execute(&source, &mut speech, &mut audio, english, &mut buffer),
        Ok(ResultPresentation::WithoutChange)
    );

    window
        .execute(&source, &mut speech, &mut audio, english, &mut buffer)
        .unwrap();
    assert_eq!(speech.announcement(), "Save button unavailable");
}
