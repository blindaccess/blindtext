//! Presentation contract: prepare whole before affecting the engine.
#![allow(clippy::unwrap_used)]
mod common;
use application_layer::{KeyboardHelpError, LearningAnnouncement, PresentHelpKeyboard};
use common::{DoubleSpeech, Failure, user_profile};
use domain::{NavigationDirection, Priority, ReaderCommand, StructuralElement};

#[test]
fn describes_parameterized_action_without_running_it_or_cancelling_speech() {
    let mut voice = DoubleSpeech::default();
    let mut space = [0; 256];
    let announcement = LearningAnnouncement::Key {
        object_name: "h",
        reader_command: Some(ReaderCommand::NavigateElementStructural {
            element: StructuralElement::Title,
            direction_value: NavigationDirection::Next,
        }),
    };
    PresentHelpKeyboard::execute(&mut voice, announcement, user_profile("es-AR"), &mut space)
        .unwrap();
    assert_eq!(voice.announcement(), "h: ir al título siguiente");
    assert_eq!((voice.beginnings, voice.cancellations), (1, 0));
    assert_eq!(voice.precedence, Some(Priority::Enqueue));
}

#[test]
fn transitions_and_unassigned_key_use_distinct_announcements() {
    let mut voice = DoubleSpeech::default();
    let mut space = [0; 256];
    for (announcement, anticipated) in [
        (
            LearningAnnouncement::TurnedOn,
            messages::START_MODE_LEARNING,
        ),
        (LearningAnnouncement::TurnedOff, messages::END_MODE_LEARNING),
        (
            LearningAnnouncement::Key {
                object_name: "ñ",
                reader_command: None,
            },
            "ñ: Sin comando asignado.",
        ),
    ] {
        PresentHelpKeyboard::execute(&mut voice, announcement, user_profile("es"), &mut space)
            .unwrap();
        assert_eq!(voice.announcement(), anticipated);
    }
    assert_eq!((voice.beginnings, voice.cancellations), (3, 0));
}

#[test]
fn english_profile_announces_lifecycle_and_keys_in_english() {
    let mut speech = DoubleSpeech::default();
    let mut buffer = [0; 256];
    let profile = user_profile("en-GB");
    let next_heading = ReaderCommand::NavigateElementStructural {
        element: StructuralElement::Title,
        direction_value: NavigationDirection::Next,
    };
    for (announcement, expected) in [
        (
            LearningAnnouncement::TurnedOn,
            "Learn mode. Press a key to learn what it does. Press Escape to exit.",
        ),
        (
            LearningAnnouncement::Key {
                object_name: "h",
                reader_command: Some(next_heading),
            },
            "h: go to the next heading",
        ),
        (
            LearningAnnouncement::Key {
                object_name: "ñ",
                reader_command: None,
            },
            "ñ: No command assigned.",
        ),
        (LearningAnnouncement::TurnedOff, "End of learn mode."),
    ] {
        PresentHelpKeyboard::execute(&mut speech, announcement, profile, &mut buffer).unwrap();
        assert_eq!(speech.announcement(), expected);
    }
    assert_eq!((speech.beginnings, speech.cancellations), (4, 0));
}

#[test]
fn unsupported_language_does_not_start_speech() {
    let mut voice = DoubleSpeech::default();
    let outcome = PresentHelpKeyboard::execute(
        &mut voice,
        LearningAnnouncement::TurnedOn,
        user_profile("fr-FR"),
        &mut [0; 256],
    );
    assert_eq!(outcome, Err(KeyboardHelpError::LanguageNoAvailable));
    assert_eq!(voice.beginnings, 0);
}

#[test]
fn empty_control_or_oversized_name_does_not_start_speech() {
    let mut voice = DoubleSpeech::default();
    for object_name in ["", " \t", "a\nb", "\0", &"a".repeat(129)] {
        let outcome = PresentHelpKeyboard::execute(
            &mut voice,
            LearningAnnouncement::Key {
                object_name,
                reader_command: None,
            },
            user_profile("es"),
            &mut [0; 256],
        );
        assert_eq!(outcome, Err(KeyboardHelpError::NameInvalid));
    }
    assert_eq!(voice.beginnings, 0);
}

#[test]
fn insufficient_space_never_presents_prefix_even_for_utf8() {
    let mut voice = DoubleSpeech::default();
    let outcome = PresentHelpKeyboard::execute(
        &mut voice,
        LearningAnnouncement::Key {
            object_name: "ñ",
            reader_command: None,
        },
        user_profile("es"),
        &mut [0; 1],
    );
    assert_eq!(outcome, Err(KeyboardHelpError::CapacityInsufficient));
    assert_eq!(voice.beginnings, 0);
}

#[test]
fn engine_rejection_is_not_reported_as_acceptance() {
    let mut voice = DoubleSpeech {
        fail_start: true,
        ..DoubleSpeech::default()
    };
    let outcome = PresentHelpKeyboard::execute(
        &mut voice,
        LearningAnnouncement::TurnedOn,
        user_profile("es"),
        &mut [0; 256],
    );
    assert_eq!(outcome, Err(KeyboardHelpError::Speech(Failure::Speech)));
    assert_eq!(voice.cancellations, 0);
}
