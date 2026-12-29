//! Presentation contract: prepare whole before affecting the engine.
#![allow(clippy::unwrap_used)]
use application_layer::{
    ChunkSpeech, KeyboardHelpError, LearningAnnouncement, PresentHelpKeyboard, SpeechEngine,
};
use domain::{
    Language, NavigationDirection, NumberStyle, Priority, Profile, PunctuationLevel, ReaderCommand,
    StructuralElement, StyleUppercase, Verbosity,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Failure {
    Speech,
    Capacity,
}

/// A voice that only keeps what it is told.
struct DoubleSpeech {
    spoken_text: [u8; 1024],
    used: usize,
    beginnings: u32,
    cancellations: u32,
    fail_start: bool,
    precedence: Option<Priority>,
}

impl Default for DoubleSpeech {
    fn default() -> Self {
        Self {
            spoken_text: [0; 1024],
            used: 0,
            beginnings: 0,
            cancellations: 0,
            fail_start: false,
            precedence: None,
        }
    }
}

impl DoubleSpeech {
    fn announcement(&self) -> &str {
        std::str::from_utf8(&self.spoken_text[..self.used]).unwrap()
    }
}

impl SpeechEngine for DoubleSpeech {
    type Error = Failure;
    fn launch(&mut self, spoken_text: &str, precedence: Priority) -> Result<(), Failure> {
        self.beginnings += 1;
        if self.fail_start {
            return Err(Failure::Speech);
        }
        let destination = self
            .spoken_text
            .get_mut(..spoken_text.len())
            .ok_or(Failure::Capacity)?;
        destination.copy_from_slice(spoken_text.as_bytes());
        self.used = spoken_text.len();
        self.precedence = Some(precedence);
        Ok(())
    }
    fn synthesize(&mut self, destination: &mut [f32]) -> Result<ChunkSpeech, Failure> {
        let quantity = destination.len().min(2);
        destination[..quantity].fill(0.5);
        Ok(ChunkSpeech {
            samples: quantity,
            completed_record: true,
        })
    }
    fn cancel(&mut self) -> Result<(), Failure> {
        self.cancellations += 1;
        Ok(())
    }
}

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
