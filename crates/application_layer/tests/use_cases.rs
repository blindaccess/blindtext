//! regressions of the observable flow, without depending on a concrete adapter.

#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used)]

mod common;

use application_layer::*;
use common::*;
use domain::{
    Language, NumberStyle, OperatingMode, Priority, Profile, PunctuationLevel, RangeText, Role,
    State, StyleUppercase, Verbosity,
};
use std::cell::Cell;
use std::time::Duration;

#[test]
fn complete_announcement_matches_state_to_role_name() {
    for (role, anticipated) in [
        (Role::View, "documentos vista ocupada"),
        (
            Role::CheckboxOfVerification,
            "documentos casilla de verificación ocupada no marcada no disponible",
        ),
        (
            Role::ControlButton,
            "documentos botón ocupado no disponible",
        ),
    ] {
        let mut data_record = accessible_object(id(1), "documentos", role);
        data_record.states.insert_item(State::Busy);
        let states_original = data_record.states;
        let objects = [data_record];
        let source_object = DoubleSource {
            objects: &objects,
            fail_operation: false,
        };
        let mut voice = DoubleSpeech::default();
        let mut audio = DoubleAudio::default();
        let mut use_case = PresentFocusChange::default();
        let mut space = [0; 128];
        assert_eq!(
            use_case.execute(
                &source_object,
                &mut voice,
                &mut audio,
                change_event(Some(id(1))),
                &mut space
            ),
            Ok(ResultPresentation::Presented)
        );
        assert_eq!(voice.announcement(), anticipated);
        assert_eq!(objects[0].states, states_original);
    }
}

#[test]
fn focus_resolves_ancestors_orders_and_translates_then_cuts_before_start() {
    let mut button = accessible_object(id(2), "guardar", Role::ElementOfList);
    button.states.insert_item(State::Focused);
    button.states.insert_item(State::Picked);
    button.index_in_parent = Some(2);
    button.amount_children = Some(0);
    button.size_of_group = Some(10);
    button.details = Some("conservar documento");
    let objects = [accessible_object(id(1), "preferencias", Role::Pane), button];
    let source_object = DoubleSource {
        objects: &objects,
        fail_operation: false,
    };
    let order = Cell::new(0);
    let mut voice = DoubleSpeech {
        order: Some(&order),
        ..DoubleSpeech::default()
    };
    let mut audio = DoubleAudio {
        order: Some(&order),
        ..DoubleAudio::default()
    };
    let mut use_case = PresentFocusChange::default();
    let mut space = [0; 256];
    let context = ChangePresentation {
        destination: Some(id(2)),
        user_profile: user_profile("es-AR"),
        ancestors_new: &[id(1)],
        selection_continues_focus: true,
    };
    assert_eq!(
        use_case.execute(&source_object, &mut voice, &mut audio, context, &mut space),
        Ok(ResultPresentation::Presented)
    );
    assert_eq!(
        voice.announcement(),
        "preferencias guardar elemento de lista tres de diez conservar documento"
    );
    assert_eq!(voice.precedence, Some(Priority::Interrupt));
    assert_eq!(
        (voice.step_cancellation, audio.step_cutoff, voice.step_start),
        (2, 1, 3)
    );
    assert_eq!(use_case.last_entry(), Some(id(2)));
    assert!(objects[1].states.includes(State::Picked));
}

#[test]
fn window_confirms_and_discards_repeated_events() {
    let objects = [accessible_object(id(1), "editor", Role::Pane)];
    let source_object = DoubleSource {
        objects: &objects,
        fail_operation: false,
    };
    let mut voice = DoubleSpeech::default();
    let mut audio = DoubleAudio::default();
    let mut use_case = PresentWindowChange::default();
    let mut space = [0; 64];
    assert_eq!(
        use_case.execute(
            &source_object,
            &mut voice,
            &mut audio,
            change_event(Some(id(1))),
            &mut space
        ),
        Ok(ResultPresentation::Presented)
    );
    assert_eq!(voice.announcement(), "editor ventana");
    assert_eq!(use_case.last_entry(), Some(id(1)));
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
    assert_eq!(
        (voice.beginnings, voice.cancellations, audio.cuts),
        (1, 1, 1)
    );
}

#[test]
fn cutoff_tries_both_destinations_and_reports_all_errors() {
    for (fail_speech, fail_audio) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut voice = DoubleSpeech {
            fail_cancellation: fail_speech,
            ..DoubleSpeech::default()
        };
        let mut audio = DoubleAudio {
            fail_cutoff: fail_audio,
            ..DoubleAudio::default()
        };
        let outcome = CutSpeech::execute(&mut voice, &mut audio);
        assert_eq!((voice.cancellations, audio.cuts), (1, 1));
        if fail_speech || fail_audio {
            assert_eq!(
                outcome,
                Err(ErrorCutoff {
                    voice: fail_speech.then_some(Failure::Speech),
                    audio: fail_audio.then_some(Failure::Audio)
                })
            );
        } else {
            assert_eq!(outcome, Ok(()));
        }
    }
}

#[test]
fn capacity_failure_never_publishes_partial_announcement_and_accepts_exact_utf8() {
    let mut button = accessible_object(id(1), "á🦀", Role::ControlButton);
    button.states.insert_item(State::Sensitive);
    let objects = [button];
    let source_object = DoubleSource {
        objects: &objects,
        fail_operation: false,
    };
    let anticipated = "á🦀 botón";
    for buffer_capacity in 0..anticipated.len() {
        let mut voice = DoubleSpeech::default();
        let mut audio = DoubleAudio::default();
        let mut use_case = PresentFocusChange::default();
        let mut space = [0; 64];
        assert_eq!(
            use_case.execute(
                &source_object,
                &mut voice,
                &mut audio,
                change_event(Some(id(1))),
                &mut space[..buffer_capacity]
            ),
            Err(PresentationError::CapacityInsufficient)
        );
        assert_eq!(
            (voice.beginnings, voice.cancellations, audio.cuts),
            (0, 0, 0)
        );
        assert_eq!(use_case.last_entry(), None);
    }
    let mut voice = DoubleSpeech::default();
    let mut audio = DoubleAudio::default();
    let mut space = [0; 64];
    assert_eq!(
        PresentFocusChange::default().execute(
            &source_object,
            &mut voice,
            &mut audio,
            change_event(Some(id(1))),
            &mut space[..anticipated.len()]
        ),
        Ok(ResultPresentation::Presented)
    );
    assert_eq!(voice.announcement(), anticipated);
}

#[test]
fn disconnected_source_and_missing_object_have_no_effects() {
    let mut source_object = DoubleSource {
        objects: &[],
        fail_operation: true,
    };
    let mut voice = DoubleSpeech::default();
    let mut audio = DoubleAudio::default();
    let mut use_case = PresentFocusChange::default();
    let mut space = [0; 128];
    assert_eq!(
        use_case.execute(
            &source_object,
            &mut voice,
            &mut audio,
            change_event(Some(id(1))),
            &mut space
        ),
        Err(PresentationError::SourceState(Failure::SourceState))
    );
    source_object.fail_operation = false;
    assert_eq!(
        use_case.execute(
            &source_object,
            &mut voice,
            &mut audio,
            change_event(Some(id(1))),
            &mut space
        ),
        Err(PresentationError::ObjectNoAvailable(id(1)))
    );
    assert_eq!(
        (voice.beginnings, voice.cancellations, audio.cuts),
        (0, 0, 0)
    );
}

#[test]
fn missing_ancestor_is_rejected_before_cutoff() {
    let objects = [accessible_object(id(2), "guardar", Role::ControlButton)];
    let source_object = DoubleSource {
        objects: &objects,
        fail_operation: false,
    };
    let mut voice = DoubleSpeech::default();
    let mut audio = DoubleAudio::default();
    let mut space = [0; 128];
    let context = ChangePresentation {
        ancestors_new: &[id(1)],
        ..change_event(Some(id(2)))
    };
    assert_eq!(
        PresentWindowChange::default().execute(
            &source_object,
            &mut voice,
            &mut audio,
            context,
            &mut space
        ),
        Err(PresentationError::ObjectNoAvailable(id(1)))
    );
    assert_eq!(
        (voice.beginnings, voice.cancellations, audio.cuts),
        (0, 0, 0)
    );
}

#[test]
fn voice_rejection_does_not_confirm_and_allows_return_to_previous_cut_object() {
    let objects = [
        accessible_object(id(1), "primero", Role::ControlButton),
        accessible_object(id(2), "segundo", Role::ControlButton),
    ];
    let source_object = DoubleSource {
        objects: &objects,
        fail_operation: false,
    };
    let mut voice = DoubleSpeech::default();
    let mut audio = DoubleAudio::default();
    let mut use_case = PresentFocusChange::default();
    let mut space = [0; 128];
    use_case
        .execute(
            &source_object,
            &mut voice,
            &mut audio,
            change_event(Some(id(1))),
            &mut space,
        )
        .unwrap();
    voice.fail_start = true;
    assert_eq!(
        use_case.execute(
            &source_object,
            &mut voice,
            &mut audio,
            change_event(Some(id(2))),
            &mut space
        ),
        Err(PresentationError::Speech(Failure::Speech))
    );
    assert_eq!(use_case.last_entry(), Some(id(1)));
    voice.fail_start = false;
    assert_eq!(
        use_case.execute(
            &source_object,
            &mut voice,
            &mut audio,
            change_event(Some(id(1))),
            &mut space
        ),
        Ok(ResultPresentation::Presented)
    );
    assert_eq!(
        (voice.beginnings, voice.cancellations, audio.cuts),
        (3, 3, 3)
    );
}

#[test]
fn partial_cutoff_blocks_start_and_allows_previous_window_retry() {
    let objects = [
        accessible_object(id(1), "primera", Role::Pane),
        accessible_object(id(2), "segunda", Role::Pane),
    ];
    let source_object = DoubleSource {
        objects: &objects,
        fail_operation: false,
    };
    let mut voice = DoubleSpeech::default();
    let mut audio = DoubleAudio::default();
    let mut use_case = PresentWindowChange::default();
    let mut space = [0; 128];
    use_case
        .execute(
            &source_object,
            &mut voice,
            &mut audio,
            change_event(Some(id(1))),
            &mut space,
        )
        .unwrap();
    audio.fail_cutoff = true;
    assert_eq!(
        use_case.execute(
            &source_object,
            &mut voice,
            &mut audio,
            change_event(Some(id(2))),
            &mut space
        ),
        Err(PresentationError::Cutoff(ErrorCutoff {
            voice: None,
            audio: Some(Failure::Audio)
        }))
    );
    assert_eq!(voice.beginnings, 1);
    assert_eq!(use_case.last_entry(), Some(id(1)));
    audio.fail_cutoff = false;
    assert_eq!(
        use_case.execute(
            &source_object,
            &mut voice,
            &mut audio,
            change_event(Some(id(1))),
            &mut space
        ),
        Ok(ResultPresentation::Presented)
    );
}

#[test]
fn focus_loss_cuts_both_and_confirms_absence_without_announcement() {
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
    assert_eq!(
        use_case.execute(
            &source_object,
            &mut voice,
            &mut audio,
            change_event(None),
            &mut []
        ),
        Ok(ResultPresentation::Clear)
    );
    assert_eq!(use_case.last_entry(), None);
    assert_eq!(
        use_case.execute(
            &source_object,
            &mut voice,
            &mut audio,
            change_event(None),
            &mut []
        ),
        Ok(ResultPresentation::WithoutChange)
    );
    assert_eq!(
        (voice.beginnings, voice.cancellations, audio.cuts),
        (1, 2, 2)
    );
}

#[test]
fn source_input_and_pointer_doubles_respect_borrowed_views() {
    let objects = [accessible_object(id(1), "aé🦀", Role::ControlButton)];
    let mut source_object = DoubleSource {
        objects: &objects,
        fail_operation: false,
    };
    assert_eq!(source_object.next_event(), Ok(None));
    assert_eq!(
        source_object.spoken_text(id(1), RangeText::new_item(1, 3, 3).unwrap()),
        Ok(Some("é🦀"))
    );
    assert_eq!(source_object.grid_cell(id(1), 0, 0), Ok(None));
    assert_eq!(source_object.actions(id(1)).unwrap(), []);
    assert_eq!(
        source_object.execute_action(id(1), 0),
        Err(Failure::SourceState)
    );
    let mut input_entry = DoubleInput::default();
    let key_button = Key {
        object_name: "escape",
        modifiers: &[],
        pressed_key: true,
    };
    input_entry.capture_record(&[key_button]).unwrap();
    input_entry.set_mode(OperatingMode::Focus).unwrap();
    assert_eq!(
        (
            input_entry.grabs,
            input_entry.operation_mode,
            input_entry.next_key().unwrap()
        ),
        (1, Some(OperatingMode::Focus), None)
    );
    assert_eq!(
        DoublePointer(Some(id(1))).object_under_pointer(),
        Ok(Some(id(1)))
    );
}

#[test]
fn speech_audio_and_braille_doubles_use_caller_destinations() {
    let mut voice = DoubleSpeech::default();
    let mut samples = [0.0; 4];
    assert_eq!(
        voice.synthesize(&mut samples),
        Ok(ChunkSpeech {
            samples: 2,
            completed_record: true
        })
    );
    assert_eq!(&samples[..2], &[0.5; 2]);
    assert_eq!(DoubleAudio::default().author(&samples[..2]), Ok(2));
    let mut braille = DoubleBraille::default();
    braille.author(&[1, 2, 3]).unwrap();
    assert_eq!(braille.quantity, 3);
    assert_eq!(braille.next_key(), Ok(None));
}

#[test]
fn math_configuration_and_measurement_doubles_expose_results() {
    assert_eq!(DoubleSelector.select_item(), Ok(DeviceInference(1)));
    let mut spoken_text = [0; 3];
    let mut cells = [0; 1];
    assert_eq!(
        DoubleMathematics.transform("<cn>1</cn>", &mut spoken_text, &mut cells),
        Ok(ConversionMathematics {
            bytes_speech: 3,
            cells_braille: 1
        })
    );
    assert_eq!((&spoken_text, &cells), (b"uno", &[1]));
    let user_profile = Profile {
        object_name: "personal",
        language: Language::new_item("es-AR").unwrap(),
        verbosity: Verbosity::Brief,
        level_score: PunctuationLevel::Several,
        style_uppercase: StyleUppercase::Nothing,
        style_numbers: NumberStyle::Words,
    };
    let mut preferences = DoublePreferences {
        user_profile,
        guardados: 0,
    };
    preferences.store_value(user_profile).unwrap();
    assert_eq!(preferences.read_from("personal"), Ok(Some(user_profile)));
    assert_eq!(preferences.read_from("ausente"), Ok(None));
    assert_eq!(preferences.guardados, 1);
    let clock = DoubleClock(Duration::from_millis(4));
    let mut registration = DoubleRecord::default();
    let nanos = u64::try_from(clock.currently().as_nanos()).unwrap();
    registration.stamp(3, 7, nanos);
    assert_eq!(registration.last_item, Some((3, 7, 4_000_000)));
    assert_eq!(registration.losses(), 0);
}
