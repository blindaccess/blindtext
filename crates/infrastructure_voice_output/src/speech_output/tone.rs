//! The reader's tones are written into the audio ring between the phrase in progress and the next.

use application_layer::AudioOutput;
use domain::ProgressPercent;
use infrastructure_audio::{
    ErrorStreamAudio, MarkAudio, SOUND_CAPITAL, SOUND_PROGRESS_HIGH, SOUND_PROGRESS_LOW,
    SOUND_PROGRESS_MIDDLE, SOUND_SPELLING, SOUND_WEB_FOCUS, SOUND_WEB_NAVIGATION,
};

use super::{Progress, SpeechOutput, Tone, VoiceBroken};

/// Pending tone and the generation that requested it, if it depends on a phrase.
pub(super) struct PendingTone {
    /// First sample of the tone the ring has not yet accepted.
    offset: usize,
    mark: Option<MarkAudio>,
    sound: &'static str,
}

/// The tone samples still to write; empty if it went out whole.
fn remaining(tone: &[f32], offset: usize) -> &[f32] {
    tone.get(offset..).unwrap_or(&[])
}

// A higher tone as the task goes on.
fn sound_of_progress(percent: ProgressPercent) -> &'static str {
    match percent.value() {
        0..=33 => SOUND_PROGRESS_LOW,
        34..=66 => SOUND_PROGRESS_MIDDLE,
        _ => SOUND_PROGRESS_HIGH,
    }
}

impl SpeechOutput {
    // Keeps a tone until it may sound. How far a task is waits for any other one.
    pub(super) fn arm(&mut self, tone: Tone) {
        match tone {
            Tone::WebMode {
                is_navigation: true,
            } => self.arm_before_next_order(SOUND_WEB_NAVIGATION),
            Tone::WebMode {
                is_navigation: false,
            } => self.arm_before_next_order(SOUND_WEB_FOCUS),
            Tone::Capital => self.arm_before_next_order(SOUND_CAPITAL),
            Tone::Spelling => self.arm_tone(SOUND_SPELLING),
            Tone::Progress(percent) if self.tone.is_none() => {
                self.arm_tone(sound_of_progress(percent));
            }
            Tone::Progress(_) => {}
        }
    }

    // Arms a tone tied to no phrase, so it plays before the next order starts.
    fn arm_before_next_order(&mut self, sound: &'static str) {
        if self.silence.active() {
            return;
        }
        self.tone = Some(PendingTone {
            offset: 0,
            mark: None,
            sound,
        });
    }

    // Keeps the pending mode change when replacing a focus phrase.
    pub(super) fn discard_phrase_tone(&mut self) {
        let belongs = |tone: &PendingTone| {
            tone.mark.is_some() || tone.offset != 0 || tone.sound == SOUND_CAPITAL
        };
        if self.tone.as_ref().is_some_and(belongs) {
            self.tone = None;
        }
    }

    // Binds the tone to the audio generation that requested it.
    fn arm_tone(&mut self, sound: &'static str) {
        if self.silence.active() || self.tone.as_ref().is_some_and(|tone| tone.mark.is_none()) {
            return;
        }
        self.tone = self.control_audio.current_item().map(|mark| PendingTone {
            offset: 0,
            mark: Some(mark),
            sound,
        });
    }

    /// Sounds the tone if the phrase in progress has ended and no other is running.
    pub(super) fn tone_at_boundary(&mut self) -> Result<Option<Progress>, VoiceBroken> {
        let idle = self.from == self.until && (self.completed_record || !self.active);
        if self.tone.is_none() || !idle {
            return Ok(None);
        }
        let progress = self.play_tone()?;
        Ok((progress.advanced || self.tone.is_some()).then_some(progress))
    }

    /// Sounds the tone before the first chunk of the next order, which waits its turn.
    pub(super) fn tone_before_order(
        &mut self,
        advance: Progress,
    ) -> Result<Option<Progress>, VoiceBroken> {
        if self.tone.is_none() || self.start_pending.is_none() {
            return Ok(None);
        }
        let progress = self.play_tone()?;
        Ok(self.tone.is_some().then_some(Progress {
            advanced: advance.advanced || progress.advanced,
            ..progress
        }))
    }

    /// Writes what the ring accepts of the pending tone.
    fn play_tone(&mut self) -> Result<Progress, VoiceBroken> {
        let Some(pending) = self.tone.as_mut() else {
            return Ok(Progress::default());
        };
        let tone = self.sounds.retrieve_value(pending.sound).unwrap_or(&[]);
        let pending_samples = remaining(tone, pending.offset);
        if pending_samples.is_empty()
            || pending
                .mark
                .as_ref()
                .is_some_and(|mark| !self.control_audio.is_up_to_date(mark))
        {
            self.tone = None;
            return Ok(Progress::default());
        }
        let accepted_items = match self.producer.author(pending_samples) {
            Ok(accepted_items) => accepted_items,
            Err(ErrorStreamAudio::GenerationObsolete) => {
                self.discard_phrase_tone();
                return Ok(Progress::default());
            }
            Err(error) => return Err(VoiceBroken::new(error)),
        };
        pending.offset += accepted_items;
        if pending.offset >= tone.len() {
            self.tone = None;
            self.producer.finish_phrase();
        }
        Ok(Progress {
            wrote_value: accepted_items > 0,
            advanced: accepted_items > 0,
            blocked_item: accepted_items == 0,
            order: None,
        })
    }
}

#[cfg(test)]
mod test_suite {
    use super::remaining;

    // What remains shrinks with the advance and never goes past the tone.
    #[test]
    fn remaining_follows_offset() {
        let tone = [0.1, 0.2, 0.3];
        assert_eq!(remaining(&tone, 0).len(), 3);
        assert_eq!(remaining(&tone, 2), &[0.3]);
        assert_eq!(remaining(&tone, 3), &[] as &[f32]);
        assert_eq!(remaining(&tone, 9), &[] as &[f32]);
    }
}
