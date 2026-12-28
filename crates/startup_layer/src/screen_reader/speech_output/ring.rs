//! Writing the voice chunks into the audio ring.

use std::error::Error;
use std::time::Instant;

use application_layer::AudioOutput;
use infrastructure_audio::ErrorStreamAudio;
use infrastructure_speech::ErrorEngineSpeech;

use super::{EventOrderSpeech, Progress, SAMPLES_PER_CHUNK, SpeechOutput, Unheard};

impl SpeechOutput {
    // Say whether there is a phrase in progress, or one whose end the callback has not taken yet.
    pub(in crate::screen_reader) fn sounds(&self) -> bool {
        self.active || self.producer.is_ahead()
    }

    /// One pass: takes a chunk from espeak if none is pending and writes what the audio ring
    /// accepts. An announcement that espeak discards or fails ends without cutting the loop.
    ///
    /// # Errors
    /// The voice engine died or the audio flow stopped accepting samples.
    pub fn move_ahead(&mut self) -> Result<Progress, Box<dyn Error>> {
        if let Some(silence) = self.owed.silence.take() {
            return Ok(Progress {
                advanced: true,
                order: Some(silence),
                ..Progress::default()
            });
        }
        if let Some(progress) = self.tone_at_boundary()? {
            return Ok(progress);
        }
        if !self.reactivate() {
            return Ok(self.end_after_failure());
        }
        let mut advance = Progress::default();
        if self.desde == self.hasta && !self.completed_record {
            advance = self.remove_chunk()?;
        }
        if let Some(progress) = self.tone_before_order(advance)? {
            return Ok(progress);
        }
        self.write_turn(advance)
    }

    /// Requests PCM from the engine and keeps the start associated with the chunk until it is
    /// written.
    fn remove_chunk(&mut self) -> Result<Progress, Box<dyn Error>> {
        let audio_chunk = match self.engine.synthesize_per_order(&mut self.audio_chunk) {
            Ok(audio_chunk) => audio_chunk,
            Err(
                ErrorEngineSpeech::AnnouncementDiscarded { id }
                | ErrorEngineSpeech::AnnouncementFailed { id, .. }
                | ErrorEngineSpeech::AnnouncementPiper { id, .. }
                | ErrorEngineSpeech::AnnouncementRhvoice { id, .. }
                | ErrorEngineSpeech::AnnouncementIpa { id, .. },
            ) => {
                self.complete();
                self.last_started = self.last_started.max(id);
                self.failed = Some(id);
                self.memory.drop_failed(id);
                self.causes.drop_failed(id);
                return Ok(Progress {
                    advanced: true,
                    order: Some(EventOrderSpeech::Failure(id)),
                    ..Progress::default()
                });
            }
            Err(ErrorEngineSpeech::FailureSetting { .. }) => {
                self.owed.setting = true;
                return Ok(Progress {
                    advanced: true,
                    ..Progress::default()
                });
            }
            Err(error) => return Err(error.into()),
        };
        self.desde = 0;
        self.hasta = audio_chunk.samples.min(SAMPLES_PER_CHUNK);
        self.completed_record = audio_chunk.completed_record;
        self.start_pending =
            infrastructure_speech::engine_reader::take_start_order(&mut self.engine);
        Ok(Progress {
            advanced: self.hasta > 0 || self.completed_record,
            ..Progress::default()
        })
    }

    /// Tells once that the engine goes on without a setting that it could not take.
    pub(in crate::screen_reader) const fn take_lost_setting(&mut self) -> bool {
        std::mem::replace(&mut self.owed.setting, false)
    }

    /// Writes the pending chunk and closes the phrase if nothing is left to write.
    pub(super) fn write_turn(&mut self, mut advance: Progress) -> Result<Progress, Box<dyn Error>> {
        let (accepted_items, blocked_item) = self.pass_to_the_audio()?;
        advance.wrote_value = accepted_items > 0;
        advance.advanced |= advance.wrote_value;
        advance.blocked_item = blocked_item;
        if advance.wrote_value {
            advance.order = self.start_pending.take().map(EventOrderSpeech::Start);
            if let Some(EventOrderSpeech::Start(id)) = advance.order {
                self.last_started = id;
                self.memory.start(id, Instant::now());
                self.failed = None;
            }
        }
        if self.active && self.desde == self.hasta && self.completed_record {
            self.active = false;
            // Nothing is left to write: the silence that follows is the phrase's end.
            self.producer.finish_phrase();
            // a start goes first, and the end of a line without sound is told in the next pass
            let silent = self.take_silent_order();
            if advance.order.is_none() {
                advance.order = silent;
            } else {
                self.owed.silence = silent;
            }
            self.memory
                .end_before(self.last_started.saturating_add(1), Instant::now());
        }
        Ok(advance)
    }

    // Tell that nothing is left after an order that failed. If it was a notice, the line that it
    // left out will never sound.
    pub(super) fn end_after_failure(&mut self) -> Progress {
        let order = self.failed.take().map(EventOrderSpeech::Silence);
        Progress {
            advanced: order.is_some(),
            order,
            ..Progress::default()
        }
    }

    // Name the last order if the engine is done with it and it had no sound, as a line of signs.
    fn take_silent_order(&mut self) -> Option<EventOrderSpeech> {
        let id = self.engine.last_order();
        let silent = id > self.last_started && self.engine.without_activity();
        silent.then(|| {
            self.last_started = id;
            EventOrderSpeech::Silence(id)
        })
    }

    /// Writes what is pending into the audio ring. Returns how many samples it accepted and whether
    /// it accepted none of those there were (no room, not that there was nothing).
    fn pass_to_the_audio(&mut self) -> Result<(usize, bool), Box<dyn Error>> {
        let per_write = self.desde < self.hasta;
        let accepted_items = self.write_pending()?;
        Ok((
            accepted_items,
            per_write && accepted_items == 0 && self.desde < self.hasta,
        ))
    }

    /// Writes into the audio ring whatever it accepts of the pending chunk and returns how many.
    fn write_pending(&mut self) -> Result<usize, Box<dyn Error>> {
        let Some(pending) = self.audio_chunk.get(self.desde..self.hasta) else {
            self.complete();
            return Ok(0);
        };
        if pending.is_empty() {
            return Ok(0);
        }
        match self.producer.author(pending) {
            Ok(accepted_items) => {
                self.desde += accepted_items;
                Ok(accepted_items)
            }
            // Another cut invalidated the generation: what is pending no longer applies.
            Err(ErrorStreamAudio::GenerationObsolete) => {
                self.complete();
                Ok(0)
            }
            Err(error) => Err(error.into()),
        }
    }

    /// Leaves the output with no phrase and no pending chunk, and discards what remained to write.
    pub(super) fn complete(&mut self) {
        self.discard_phrase_tone();
        self.desde = 0;
        self.hasta = 0;
        self.start_pending = None;
        self.owed.silence = None;
        self.completed_record = false;
        self.active = false;
        self.producer.finish_phrase();
    }

    // Take what the voice had left when it was cut.
    pub(in crate::screen_reader) fn take_unheard(&mut self) -> Unheard {
        self.memory.take_unheard(Instant::now())
    }

    // What was cut is not kept.
    pub(in crate::screen_reader) fn forget_unheard(&mut self) {
        self.memory.forget();
    }
}
