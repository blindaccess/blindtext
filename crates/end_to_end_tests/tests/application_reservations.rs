//! safe measurement of the application path with fixed-capacity doubles.

#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used)]

#[path = "../../application_layer/tests/common/mod.rs"]
mod common;

use application_layer::*;
use common::*;
use domain::Role;
use ffi_linux::{AllocatorCounter, count_reservations};
use std::hint::black_box;

#[global_allocator]
static ALLOCATOR: AllocatorCounter = AllocatorCounter;

#[test]
fn control_detects_real_reservation() {
    let (_, reservations) = count_reservations(|| black_box(vec![0_u8; 4096]));
    assert!(reservations > 0);
}

#[test]
fn focus_window_and_cutoff_do_not_allocate() {
    let objects = [
        accessible_object(id(1), "configuración", Role::Pane),
        accessible_object(id(2), "á🦀", Role::ControlButton),
    ];
    let source_object = DoubleSource {
        objects: &objects,
        fail_operation: false,
    };
    let mut voice = DoubleSpeech::default();
    let mut audio = DoubleAudio::default();
    let mut navigation_target = PresentFocusChange::default();
    let mut pane = PresentWindowChange::default();
    let mut space = [0; 256];
    let ancestor_nodes = [id(1)];
    let context = ChangePresentation {
        ancestors_new: &ancestor_nodes,
        ..change_event(Some(id(2)))
    };
    let ((presentation_focus, presentation_window, cutoff), reservations) =
        count_reservations(|| {
            let navigation_target = navigation_target.execute(
                &source_object,
                &mut voice,
                &mut audio,
                black_box(context),
                &mut space,
            );
            let pane = pane.execute(
                &source_object,
                &mut voice,
                &mut audio,
                change_event(Some(id(1))),
                &mut space,
            );
            let cutoff = CutSpeech::execute(&mut voice, &mut audio);
            (navigation_target, pane, cutoff)
        });
    assert_eq!(presentation_focus, Ok(ResultPresentation::Presented));
    assert_eq!(presentation_window, Ok(ResultPresentation::Presented));
    assert_eq!(cutoff, Ok(()));
    assert_eq!(
        (voice.beginnings, voice.cancellations, audio.cuts),
        (2, 3, 3)
    );
    assert_eq!(reservations, 0);
}

#[test]
fn preparation_errors_and_cutoff_do_not_allocate() {
    let objects = [accessible_object(id(1), "configuración", Role::Pane)];
    let source_object = DoubleSource {
        objects: &objects,
        fail_operation: false,
    };
    let mut voice = DoubleSpeech {
        fail_cancellation: true,
        ..DoubleSpeech::default()
    };
    let mut audio = DoubleAudio {
        fail_cutoff: true,
        ..DoubleAudio::default()
    };
    let mut use_case = PresentFocusChange::default();
    let destination = change_event(Some(id(1)));
    let ((preparation, cutoff), reservations) = count_reservations(|| {
        let preparation =
            use_case.execute(&source_object, &mut voice, &mut audio, destination, &mut []);
        (preparation, CutSpeech::execute(&mut voice, &mut audio))
    });
    assert_eq!(preparation, Err(PresentationError::CapacityInsufficient));
    assert_eq!(
        cutoff,
        Err(ErrorCutoff {
            voice: Some(Failure::Speech),
            audio: Some(Failure::Audio)
        })
    );
    assert_eq!(reservations, 0);
}
