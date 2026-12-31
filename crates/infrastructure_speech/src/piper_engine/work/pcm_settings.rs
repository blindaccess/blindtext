//! Optional tone and duration adjustment before Daniela's PCM ring.

use std::time::Duration;

use concurrency::MarkGeneration;
use domain::{DanielaDuration, DanielaPitch};
use ffi_rubberband::EngineRubberband;

use crate::piper::{
    AcceptancePcmPiper, SAMPLES_PER_FRAME, StateStreamPiper, StreamSegmentsPiper, ValidityPiper,
};

use super::super::pcm::BlockPcm;
use super::super::tone_pcm::{Publisher, TonePcm};
use super::{ErrorPiperEngine, Order, StateThread, blocks};

pub(super) type Setting = TonePcm<EngineRubberband>;

pub(super) fn prepare(
    frequency: u32,
    tone: DanielaPitch,
    duration: DanielaDuration,
) -> Result<Option<Setting>, ErrorPiperEngine> {
    if tone == DanielaPitch::default() && duration == DanielaDuration::default() {
        return Ok(None);
    }
    let relation_tone = f64::from(tone.percentage()) / 100.0;
    let relation_time = f64::from(duration.percentage()) / 100.0;
    let engine = EngineRubberband::prepare(frequency, relation_tone, relation_time)
        .map_err(ErrorPiperEngine::PrepareTone)?;
    Ok(Some(TonePcm::new(engine, duration.percentage())))
}

/// The audio that the setting keeps until more arrives.
pub(super) fn held_audio(
    setting: Option<&mut Setting>,
    frequency: u32,
) -> Result<Duration, ErrorPiperEngine> {
    let held = setting.map_or(Ok(0), TonePcm::measure_held);
    let samples = held.map_err(ErrorPiperEngine::Tone)?;
    Ok(blocks::playing_time(samples as u64, frequency))
}

/// Single-order audio destination, bound to the generation that admitted it.
pub(super) struct Destination<'a, 'threadlet> {
    current_status: &'a mut StateThread<'threadlet>,
    mark: MarkGeneration,
    startup_state: Option<u64>,
    /// Keeps the samples in the capture only.
    silent: bool,
    capture: Option<&'a mut super::cache::Capture>,
}

impl<'a, 'threadlet> Destination<'a, 'threadlet> {
    pub(super) fn new(current_status: &'a mut StateThread<'threadlet>, order: &Order) -> Self {
        Self {
            current_status,
            mark: order.mark,
            startup_state: Some(order.id),
            silent: order.silent,
            capture: None,
        }
    }

    pub(super) fn with_capture(mut self, capture: Option<&'a mut super::cache::Capture>) -> Self {
        self.capture = capture;
        self
    }

    pub(super) fn validity(&self) -> ValidityPiper<'threadlet> {
        ValidityPiper::of_order(self.current_status.generations, self.mark)
    }

    /// The audio that is left to play when a piece starts.
    pub(super) fn audio_ahead(&self, frequency: u32) -> Duration {
        if self.silent {
            return NO_HURRY;
        }
        blocks::pending_audio(self.current_status, self.mark, frequency)
    }

    // Store a phrase in advance. One that does not fit is not worth more work.
    fn store(&mut self, samples: &[f32]) -> bool {
        self.current_state()
            && self
                .capture
                .as_deref_mut()
                .is_some_and(|capture| capture.add_to_end(samples))
    }

    fn receive(
        &mut self,
        samples: &[f32],
        frequency: u32,
        setting: Option<&mut Setting>,
    ) -> Result<AcceptancePcmPiper, ErrorPiperEngine> {
        let Some(setting) = setting else {
            if self.silent {
                let stored = self.store(samples);
                return Ok(silent_acceptance(stored));
            }
            let acceptance = blocks::write_segment(
                samples,
                self.current_status,
                self.mark,
                frequency,
                &mut self.startup_state,
            );
            if matches!(acceptance, AcceptancePcmPiper::Queued { .. })
                && let Some(capture) = self.capture.as_deref_mut()
            {
                capture.add_to_end(samples);
            }
            return Ok(acceptance);
        };
        setting
            .feed_input(samples, self)
            .map_err(ErrorPiperEngine::Tone)?;
        if self.silent {
            return Ok(silent_acceptance(self.current_state()));
        }
        Ok(blocks::occupancy(self.current_status, self.mark, frequency))
    }
}

impl Publisher for Destination<'_, '_> {
    fn current_state(&mut self) -> bool {
        self.current_status.is_wanted(self.mark)
    }

    fn publish_value(&mut self, frame_state: &[f32; SAMPLES_PER_FRAME]) -> bool {
        if self.silent {
            return self.store(frame_state);
        }
        let block_segment = BlockPcm {
            samples: *frame_state,
            mark: self.mark,
            startup_state: self.startup_state,
        };
        if !blocks::enqueue_block(self.current_status, &block_segment) {
            return false;
        }
        self.startup_state = None;
        if let Some(capture) = self.capture.as_deref_mut() {
            capture.add_to_end(frame_state);
        }
        blocks::wake_consumer(self.current_status);
        true
    }
}

/// Nobody waits for a phrase in advance, so it asks for the largest and cheapest segments.
const NO_HURRY: Duration = Duration::from_secs(60);

fn silent_acceptance(stored: bool) -> AcceptancePcmPiper {
    if stored {
        AcceptancePcmPiper::Queued {
            audio_pending: NO_HURRY,
        }
    } else {
        AcceptancePcmPiper::Denied
    }
}

pub(super) fn emit_segments(
    audio_stream: &mut StreamSegmentsPiper<'_>,
    space: &mut [f32],
    destination: &mut Destination<'_, '_>,
    frequency: u32,
    mut setting: Option<&mut Setting>,
) -> Result<(), ErrorPiperEngine> {
    if let Some(setting) = setting.as_deref_mut() {
        setting
            .launch(destination)
            .map_err(ErrorPiperEngine::Tone)?;
    }
    while move_ahead(
        audio_stream,
        space,
        destination,
        frequency,
        setting.as_deref_mut(),
    )? {}
    if let Some(setting) = setting {
        setting
            .finalize(destination)
            .map_err(ErrorPiperEngine::Tone)?;
    }
    Ok(())
}

fn move_ahead(
    audio_stream: &mut StreamSegmentsPiper<'_>,
    space: &mut [f32],
    destination: &mut Destination<'_, '_>,
    frequency: u32,
    setting: Option<&mut Setting>,
) -> Result<bool, ErrorPiperEngine> {
    let mut error = None;
    let current_status = audio_stream.emit_next(space, |samples, mark| {
        debug_assert_eq!(mark, destination.mark);
        match destination.receive(samples, frequency, setting) {
            Ok(acceptance) => acceptance,
            Err(failure) => {
                error = Some(failure);
                AcceptancePcmPiper::Denied
            }
        }
    });
    match current_status {
        // the other pieces of the phrase would hide that this one was left out
        Ok(StateStreamPiper::Completed) if !audio_stream.has_signal() => {
            Err(ErrorPiperEngine::WithoutPcm)
        }
        Ok(StateStreamPiper::Completed) => Ok(false),
        Ok(StateStreamPiper::Emitted(_)) => Ok(true),
        Ok(_) => Err(error.unwrap_or(ErrorPiperEngine::Clause)),
        Err(_) => Err(ErrorPiperEngine::Model),
    }
}

pub(super) fn emit_clip(
    mut samples: impl ExactSizeIterator<Item = f32>,
    mut destination: Destination<'_, '_>,
    mut setting: Option<&mut Setting>,
) -> Result<(), ErrorPiperEngine> {
    if let Some(setting) = setting.as_deref_mut() {
        setting
            .launch(&mut destination)
            .map_err(ErrorPiperEngine::Tone)?;
    }
    let mut frame_state = [0.0; SAMPLES_PER_FRAME];
    while samples.len() > 0 {
        fill_frame(&mut samples, &mut frame_state)?;
        if let Some(setting) = setting.as_deref_mut() {
            setting
                .feed_input(&frame_state, &mut destination)
                .map_err(ErrorPiperEngine::Tone)?;
        } else if !destination.publish_value(&frame_state) {
            return Ok(());
        }
    }
    if let Some(setting) = setting {
        setting
            .finalize(&mut destination)
            .map_err(ErrorPiperEngine::Tone)?;
    }
    Ok(())
}

fn fill_frame(
    samples: &mut impl Iterator<Item = f32>,
    frame_state: &mut [f32; SAMPLES_PER_FRAME],
) -> Result<(), ErrorPiperEngine> {
    for slot_index in frame_state {
        *slot_index = samples.next().ok_or(ErrorPiperEngine::WithoutPcm)?;
    }
    Ok(())
}
