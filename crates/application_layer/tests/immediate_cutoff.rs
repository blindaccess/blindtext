//! order and errors of the immediate cut, without dynamic memory or threads.

#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used)]

use application_layer::{
    AudioOutput, ChunkSpeech, CutSpeech, CutoffImmediate, ErrorCutoff, SpeechEngine,
};
use domain::Priority;
use std::cell::Cell;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Failure {
    Speech,
    Audio,
}

struct Speech<'a> {
    trace: &'a Cell<u8>,
    audio_already_cut: &'a Cell<bool>,
    fail_operation: bool,
}

impl SpeechEngine for Speech<'_> {
    type Error = Failure;

    fn launch(&mut self, _: &str, _: Priority) -> Result<(), Self::Error> {
        Ok(())
    }

    fn synthesize(&mut self, _: &mut [f32]) -> Result<ChunkSpeech, Self::Error> {
        Ok(ChunkSpeech {
            samples: 0,
            completed_record: true,
        })
    }

    fn cancel(&mut self) -> Result<(), Self::Error> {
        self.audio_already_cut.set(self.trace.get() == 1);
        self.trace.set(self.trace.get() | 2);
        if self.fail_operation {
            Err(Failure::Speech)
        } else {
            Ok(())
        }
    }
}

struct Audio<'a> {
    trace: &'a Cell<u8>,
    fail_operation: bool,
}

impl AudioOutput for Audio<'_> {
    type Error = Failure;

    fn author(&mut self, _: &[f32]) -> Result<usize, Self::Error> {
        Ok(0)
    }

    fn cut_off(&mut self) -> Result<(), Self::Error> {
        self.trace.set(self.trace.get() | 1);
        if self.fail_operation {
            Err(Failure::Audio)
        } else {
            Ok(())
        }
    }
}

fn destinations<'a>(
    trace: &'a Cell<u8>,
    audio_already_cut: &'a Cell<bool>,
    fail_speech: bool,
    fail_audio: bool,
) -> (Speech<'a>, Audio<'a>) {
    (
        Speech {
            trace,
            audio_already_cut,
            fail_operation: fail_speech,
        },
        Audio {
            trace,
            fail_operation: fail_audio,
        },
    )
}

#[test]
fn speech_cancellation_observes_already_cut_audio() {
    let trace = Cell::new(0);
    let audio_already_cut = Cell::new(false);
    let (mut voice, mut audio) = destinations(&trace, &audio_already_cut, false, false);

    assert_eq!(CutSpeech::execute(&mut voice, &mut audio), Ok(()));
    assert_eq!(trace.get(), 3);
    assert!(audio_already_cut.get());
}

#[test]
fn audio_error_does_not_skip_voice_attempt_and_preserves_both_errors() {
    let trace = Cell::new(0);
    let audio_already_cut = Cell::new(false);
    let (mut voice, mut audio) = destinations(&trace, &audio_already_cut, true, true);

    assert_eq!(
        CutSpeech::execute(&mut voice, &mut audio),
        Err(ErrorCutoff {
            voice: Some(Failure::Speech),
            audio: Some(Failure::Audio)
        })
    );
    assert_eq!(trace.get(), 3);
    assert!(audio_already_cut.get());
}

#[test]
fn voice_error_is_reported_after_audio_finishes() {
    let trace = Cell::new(0);
    let audio_already_cut = Cell::new(false);
    let (mut voice, mut audio) = destinations(&trace, &audio_already_cut, true, false);

    assert_eq!(
        CutSpeech::execute(&mut voice, &mut audio),
        Err(ErrorCutoff {
            voice: Some(Failure::Speech),
            audio: None
        })
    );
    assert_eq!(trace.get(), 3);
    assert!(audio_already_cut.get());
}

// the decimal sequence also detects repeated calls and order changes.
struct Control<'a> {
    trace: &'a Cell<u8>,
    step: u8,
    error: Option<Failure>,
}

impl CutoffImmediate for Control<'_> {
    type Error = Failure;

    fn cut_off(&self) -> Result<(), Self::Error> {
        self.trace.set(self.trace.get() * 10 + self.step);
        self.error.map_or(Ok(()), Err)
    }
}

#[test]
fn shared_controls_cut_audio_first_and_preserve_each_failure_combination() {
    for fail_speech in [false, true] {
        for fail_audio in [false, true] {
            let trace = Cell::new(0);
            let voice = Control {
                trace: &trace,
                step: 2,
                error: fail_speech.then_some(Failure::Speech),
            };
            let audio = Control {
                trace: &trace,
                step: 1,
                error: fail_audio.then_some(Failure::Audio),
            };
            let anticipated = if fail_speech || fail_audio {
                Err(ErrorCutoff {
                    voice: voice.error,
                    audio: audio.error,
                })
            } else {
                Ok(())
            };

            assert_eq!(CutSpeech::with_controls(&voice, &audio), anticipated);
            assert_eq!(trace.get(), 12);
        }
    }
}
