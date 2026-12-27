//! The reader's tones are written into the audio ring between the phrase in progress and the next.

use std::error::Error;

use application_layer::AudioOutput;
use domain::ProgressPercent;
use infrastructure_audio::{
    ErrorStreamAudio, MarkAudio, SOUND_CAPITAL, SOUND_PROGRESS_HIGH, SOUND_PROGRESS_LOW,
    SOUND_PROGRESS_MIDDLE, SOUND_SPELLING, SOUND_WEB_FOCUS, SOUND_WEB_NAVIGATION,
};

use super::{Progress, SpeechOutput};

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

impl SpeechOutput {
    // Arms the tone for the web mode the composer confirmed.
    pub(in crate::screen_reader) fn arm_web_mode_tone(&mut self, navigation: bool) {
        self.arm_before_next_order(if navigation {
            SOUND_WEB_NAVIGATION
        } else {
            SOUND_WEB_FOCUS
        });
    }

    // Plays the capital tone ahead of the next order, the letter that follows.
    pub(in crate::screen_reader) fn arm_capital_tone(&mut self) {
        self.arm_before_next_order(SOUND_CAPITAL);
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

    /// Arms the tone for the current generation; a cut or a new phrase discards it.
    pub(in crate::screen_reader) fn arm_spelling_tone(&mut self) {
        self.arm_tone(SOUND_SPELLING);
    }

    /// Gives a higher tone as it advances and keeps a pending spelling notice.
    pub(in crate::screen_reader) fn arm_progress_tone(&mut self, percent: ProgressPercent) {
        if self.tone.is_some() {
            return;
        }
        let sound = match percent.value() {
            0..=33 => SOUND_PROGRESS_LOW,
            34..=66 => SOUND_PROGRESS_MIDDLE,
            _ => SOUND_PROGRESS_HIGH,
        };
        self.arm_tone(sound);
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
    pub(super) fn tone_at_boundary(&mut self) -> Result<Option<Progress>, Box<dyn Error>> {
        let idle = self.desde == self.hasta && (self.completed_record || !self.active);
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
    ) -> Result<Option<Progress>, Box<dyn Error>> {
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
    fn play_tone(&mut self) -> Result<Progress, Box<dyn Error>> {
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
            Err(error) => return Err(error.into()),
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
