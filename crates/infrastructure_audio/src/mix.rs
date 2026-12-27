//! pure mono or stereo mixing of voice and sounds.

/// configuration or data error when mixing samples.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorMix {
    LengthsOfInput,
    LengthOfOutput,
    VolumeOutsideOfRange,
    PanningOutsideOfRange,
    PanningNoMono,
    SampleNoFinite,
}

/// volume and pan of a mono mix channel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChannelMix {
    volume: f32,
    panning: f32,
}

impl ChannelMix {
    /// creates a control with volume between `0.0` and `1.0`, and pan between `-1.0` and `1.0`.
    ///
    /// the pan uses linear balance: `-1.0` sends the signal only to the left; `1.0`, only to the
    /// right. at the center each output keeps the configured volume.
    ///
    /// # Errors
    ///
    /// returns [`ErrorMezcla::VolumenFueraDeRango`] for negative, greater-than-one or non-finite
    /// volumes. returns [`ErrorMezcla::PaneoFueraDeRango`] for pans outside `[-1.0, 1.0]` or
    /// non-finite.
    pub fn new_item(volume: f32, panning: f32) -> Result<Self, ErrorMix> {
        if !volume.is_finite() || !(0.0..=1.0).contains(&volume) {
            return Err(ErrorMix::VolumeOutsideOfRange);
        }
        if !panning.is_finite() || !(-1.0..=1.0).contains(&panning) {
            return Err(ErrorMix::PanningOutsideOfRange);
        }
        Ok(Self { volume, panning })
    }

    fn gains_stereo(self) -> (f64, f64) {
        let volume = f64::from(self.volume);
        let left = if self.panning > 0.0 {
            1.0 - f64::from(self.panning)
        } else {
            1.0
        };
        let right = if self.panning < 0.0 {
            1.0 + f64::from(self.panning)
        } else {
            1.0
        };
        (volume * left, volume * right)
    }
}

/// voice cut fade whose progress persists between calls to [`mezclar`].
///
/// starting the fade is a one-off action at the cut. `mezclar` advances the state once per sample,
/// and does not start it again when beginning another buffer.
#[derive(Debug, PartialEq, Eq)]
pub struct FadeCutoff {
    samples_totals: usize,
    samples_remaining: usize,
    silenciado: bool,
}

impl FadeCutoff {
    /// creates the initial state, without an active cut.
    #[must_use]
    pub const fn without_cutoff() -> Self {
        Self {
            samples_totals: 0,
            samples_remaining: 0,
            silenciado: false,
        }
    }

    /// starts a cut fade lasting the indicated number of samples.
    ///
    /// a repeated positive cut is ignored while the ramp is active or already finished; only
    /// [`Self::reanudar`] enables the state for a new voice. with zero samples the voice is
    /// silenced immediately, even if a fade is active. this method must be called at the cut, not
    /// on each call to [`mezclar`].
    pub fn launch(&mut self, samples: usize) {
        if samples == 0 {
            self.samples_totals = 0;
            self.samples_remaining = 0;
            self.silenciado = true;
        } else if !self.silenciado && self.samples_remaining == 0 {
            self.samples_totals = samples;
            self.samples_remaining = samples;
        }
    }

    /// resets the gain for a new voice generation.
    ///
    /// the caller must use it when the generation changes and discard the previous voice; it must
    /// not call it when beginning each buffer.
    pub fn resume(&mut self) {
        *self = Self::without_cutoff();
    }

    // the ratio limits the result to [0, 1]; for fades longer than 2^53 the conversion loses
    // precision, but it still produces a finite and bounded ramp.
    #[allow(clippy::cast_precision_loss)]
    pub(crate) fn gain(&self) -> f64 {
        if self.silenciado {
            0.0
        } else if self.samples_remaining == 0 {
            1.0
        } else if self.samples_totals <= 1 {
            0.0
        } else {
            (self.samples_remaining - 1) as f64 / (self.samples_totals - 1) as f64
        }
    }

    pub(crate) fn completed_record(&self) -> bool {
        self.silenciado
    }

    pub(crate) fn move_ahead(&mut self) {
        if self.samples_remaining > 0 {
            self.samples_remaining -= 1;
            if self.samples_remaining == 0 {
                self.silenciado = true;
            }
        }
    }
}

impl Default for FadeCutoff {
    fn default() -> Self {
        Self::without_cutoff()
    }
}

/// mixes two mono inputs into interleaved stereo output `[left, right, ...]`.
///
/// the output is overwritten. non-finite samples of an input are treated as silence and reported at
/// the end; non-finite values are never written. the summed values are limited to `[-1.0, 1.0]`.
/// the fade affects only the voice.
///
/// # Errors
///
/// returns [`ErrorMezcla::LongitudesDeEntrada`] if the inputs have different lengths,
/// [`ErrorMezcla::LongitudDeSalida`] if the output does not have two samples per input frame, or
/// [`ErrorMezcla::MuestraNoFinita`] if any input contains `NaN` or infinity. on a non-finite
/// sample, the mix completes treating that sample as silence and leaving the output at finite
/// values.
pub fn blend(
    voice: &[f32],
    sounds: &[f32],
    output_result: &mut [f32],
    channel_speech: ChannelMix,
    channel_sounds: ChannelMix,
    fade: &mut FadeCutoff,
) -> Result<(), ErrorMix> {
    if voice.len() != sounds.len() {
        return Err(ErrorMix::LengthsOfInput);
    }
    let length_expected = voice.len().checked_mul(2).ok_or(ErrorMix::LengthOfOutput)?;
    if output_result.len() != length_expected {
        return Err(ErrorMix::LengthOfOutput);
    }

    let (speech_left, speech_right) = channel_speech.gains_stereo();
    let (sounds_left, sounds_right) = channel_sounds.gains_stereo();
    let mut sample_no_finite = false;

    for ((&voice, &sound), frame_state) in voice
        .iter()
        .zip(sounds)
        .zip(output_result.as_chunks_mut::<2>().0)
    {
        let sample_speech = sample_finite(voice, &mut sample_no_finite);
        let sample_sound = sample_finite(sound, &mut sample_no_finite);
        let gain_fade = fade.gain();
        frame_state[0] =
            bound(sample_speech * speech_left * gain_fade + sample_sound * sounds_left);
        frame_state[1] =
            bound(sample_speech * speech_right * gain_fade + sample_sound * sounds_right);
        fade.move_ahead();
    }

    if sample_no_finite {
        Err(ErrorMix::SampleNoFinite)
    } else {
        Ok(())
    }
}

// the clamp guarantees a finite value within [-1, 1] before converting.
#[allow(clippy::cast_possible_truncation)]
fn bound(demonstration: f64) -> f32 {
    demonstration.clamp(-1.0, 1.0) as f32
}

impl ChannelMix {
    /// indicates whether the control can be applied to a mono output unambiguously.
    pub(crate) const fn allows_mono(self) -> bool {
        self.panning == 0.0
    }
}

/// mixes two mono sources into an overwritten mono output.
///
/// non-finite values are replaced with silence and reported; the sum is limited to `[-1.0, 1.0]`.
/// the pan must be zero, because a mono output has no left and right channels.
///
/// # Errors
/// returns the existing length errors, `PaneoNoMono` for a pan other than zero, and
/// `MuestraNoFinita` if an input contains `NaN` or infinity.
pub fn mix_mono(
    voice: &[f32],
    sounds: &[f32],
    output_result: &mut [f32],
    channel_speech: ChannelMix,
    channel_sounds: ChannelMix,
) -> Result<(), ErrorMix> {
    if voice.len() != sounds.len() {
        return Err(ErrorMix::LengthsOfInput);
    }
    if output_result.len() != voice.len() {
        return Err(ErrorMix::LengthOfOutput);
    }
    validate_channels_mono(channel_speech, channel_sounds)?;

    let volume_speech = f64::from(channel_speech.volume);
    let volume_sounds = f64::from(channel_sounds.volume);
    let mut sample_no_finite = false;
    for ((&sample_speech, &sample_sound), destination) in
        voice.iter().zip(sounds).zip(output_result.iter_mut())
    {
        let sample_speech = sample_finite(sample_speech, &mut sample_no_finite);
        let sample_sound = sample_finite(sample_sound, &mut sample_no_finite);
        *destination = bound(sample_speech * volume_speech + sample_sound * volume_sounds);
    }
    if sample_no_finite {
        Err(ErrorMix::SampleNoFinite)
    } else {
        Ok(())
    }
}

pub(crate) fn validate_channels_mono(
    voice: ChannelMix,
    sounds: ChannelMix,
) -> Result<(), ErrorMix> {
    if !voice.allows_mono() || !sounds.allows_mono() {
        return Err(ErrorMix::PanningNoMono);
    }
    Ok(())
}

fn sample_finite(demonstration: f32, no_finite: &mut bool) -> f64 {
    if demonstration.is_finite() {
        f64::from(demonstration)
    } else {
        *no_finite = true;
        0.0
    }
}

#[cfg(test)]
mod test_suite {
    #![allow(clippy::unwrap_used)]

    use super::{ChannelMix, ErrorMix, FadeCutoff, blend};

    fn audio_channel(volume: f32, panning: f32) -> ChannelMix {
        ChannelMix::new_item(volume, panning).unwrap()
    }

    #[test]
    fn panning_sends_each_channel_to_its_stereo_side() {
        let voice = [0.75];
        let sounds = [0.0];
        let mut output_result = [0.0; 2];
        let mut fade = FadeCutoff::without_cutoff();

        blend(
            &voice,
            &sounds,
            &mut output_result,
            audio_channel(1.0, -1.0),
            audio_channel(0.0, 0.0),
            &mut fade,
        )
        .unwrap();
        assert_eq!(output_result, [0.75, 0.0]);

        blend(
            &voice,
            &sounds,
            &mut output_result,
            audio_channel(1.0, 1.0),
            audio_channel(0.0, 0.0),
            &mut fade,
        )
        .unwrap();
        assert_eq!(output_result, [0.0, 0.75]);
    }

    #[test]
    fn volume_is_applied_separately_to_speech_and_sounds() {
        let mut output_result = [0.0; 2];
        let mut fade = FadeCutoff::without_cutoff();
        blend(
            &[0.8],
            &[0.8],
            &mut output_result,
            audio_channel(0.5, 0.0),
            audio_channel(0.25, 0.0),
            &mut fade,
        )
        .unwrap();
        assert_eq!(output_result, [0.6, 0.6]);
    }

    #[test]
    fn fade_continues_across_calls_without_trimming_sounds() {
        let mut fade = FadeCutoff::without_cutoff();
        fade.launch(3);
        let sounds = [0.25];
        let mut output_result = [0.0; 2];

        for expected_speech in [0.5, 0.25, 0.0] {
            blend(
                &[0.5],
                &sounds,
                &mut output_result,
                audio_channel(1.0, 0.0),
                audio_channel(1.0, 0.0),
                &mut fade,
            )
            .unwrap();
            assert_eq!(
                output_result,
                [expected_speech + 0.25, expected_speech + 0.25]
            );
        }

        blend(
            &[0.5],
            &sounds,
            &mut output_result,
            audio_channel(1.0, 0.0),
            audio_channel(1.0, 0.0),
            &mut fade,
        )
        .unwrap();
        assert_eq!(output_result, [0.25, 0.25]);

        fade.resume();
        blend(
            &[0.5],
            &sounds,
            &mut output_result,
            audio_channel(1.0, 0.0),
            audio_channel(1.0, 0.0),
            &mut fade,
        )
        .unwrap();
        assert_eq!(output_result, [0.75, 0.75]);
    }

    #[test]
    fn second_cutoff_during_fade_does_not_reset_progress() {
        let voice = [0.5];
        let sounds = [0.0];
        let mut output_result = [0.0; 2];
        let mut fade = FadeCutoff::without_cutoff();
        fade.launch(3);

        blend(
            &voice,
            &sounds,
            &mut output_result,
            audio_channel(1.0, 0.0),
            audio_channel(0.0, 0.0),
            &mut fade,
        )
        .unwrap();
        assert_eq!(output_result, [0.5, 0.5]);

        fade.launch(5);
        blend(
            &voice,
            &sounds,
            &mut output_result,
            audio_channel(1.0, 0.0),
            audio_channel(0.0, 0.0),
            &mut fade,
        )
        .unwrap();
        assert_eq!(output_result, [0.25, 0.25]);

        fade.launch(7);
        blend(
            &voice,
            &sounds,
            &mut output_result,
            audio_channel(1.0, 0.0),
            audio_channel(0.0, 0.0),
            &mut fade,
        )
        .unwrap();
        assert_eq!(output_result, [0.0, 0.0]);
    }

    #[test]
    fn positive_cutoff_after_completion_stays_masked_until_resume() {
        let voice = [0.5];
        let sounds = [0.25];
        let mut output_result = [0.0; 2];
        let mut fade = FadeCutoff::without_cutoff();
        fade.launch(1);

        blend(
            &voice,
            &sounds,
            &mut output_result,
            audio_channel(1.0, 0.0),
            audio_channel(1.0, 0.0),
            &mut fade,
        )
        .unwrap();
        assert_eq!(output_result, [0.25, 0.25]);

        fade.launch(4);
        blend(
            &voice,
            &sounds,
            &mut output_result,
            audio_channel(1.0, 0.0),
            audio_channel(1.0, 0.0),
            &mut fade,
        )
        .unwrap();
        assert_eq!(output_result, [0.25, 0.25]);

        fade.resume();
        blend(
            &voice,
            &sounds,
            &mut output_result,
            audio_channel(1.0, 0.0),
            audio_channel(1.0, 0.0),
            &mut fade,
        )
        .unwrap();
        assert_eq!(output_result, [0.75, 0.75]);
    }

    #[test]
    fn zero_gain_mutes_even_with_active_ramp() {
        let mut fade = FadeCutoff::without_cutoff();
        fade.launch(1);
        let mut output_result = [0.0; 2];
        blend(
            &[0.8],
            &[0.0],
            &mut output_result,
            audio_channel(1.0, 0.0),
            audio_channel(0.0, 0.0),
            &mut fade,
        )
        .unwrap();
        assert_eq!(output_result, [0.0, 0.0]);

        fade.resume();
        fade.launch(3);
        blend(
            &[0.8],
            &[0.0],
            &mut output_result,
            audio_channel(1.0, 0.0),
            audio_channel(0.0, 0.0),
            &mut fade,
        )
        .unwrap();
        assert_eq!(output_result, [0.8, 0.8]);

        fade.launch(0);
        blend(
            &[0.8],
            &[0.0],
            &mut output_result,
            audio_channel(1.0, 0.0),
            audio_channel(0.0, 0.0),
            &mut fade,
        )
        .unwrap();
        assert_eq!(output_result, [0.0, 0.0]);
    }

    #[test]
    fn mixing_clamps_sum_and_rejects_nonfinite_configuration() {
        let mut output_result = [0.0; 2];
        let mut fade = FadeCutoff::without_cutoff();
        assert_eq!(
            ChannelMix::new_item(f32::NAN, 0.0),
            Err(ErrorMix::VolumeOutsideOfRange)
        );
        assert_eq!(
            ChannelMix::new_item(f32::INFINITY, 0.0),
            Err(ErrorMix::VolumeOutsideOfRange)
        );
        assert_eq!(
            ChannelMix::new_item(1.0, f32::INFINITY),
            Err(ErrorMix::PanningOutsideOfRange)
        );
        blend(
            &[0.8],
            &[0.8],
            &mut output_result,
            audio_channel(1.0, 0.0),
            audio_channel(1.0, 0.0),
            &mut fade,
        )
        .unwrap();
        assert_eq!(output_result, [1.0, 1.0]);
    }

    #[test]
    fn nan_sample_error_keeps_output_finite() {
        let mut output_result = [5.0; 4];
        let mut fade = FadeCutoff::without_cutoff();
        assert_eq!(
            blend(
                &[f32::NAN, f32::INFINITY],
                &[0.25, 0.25],
                &mut output_result,
                audio_channel(1.0, 0.0),
                audio_channel(1.0, 0.0),
                &mut fade,
            ),
            Err(ErrorMix::SampleNoFinite)
        );
        assert_eq!(output_result, [0.25, 0.25, 0.25, 0.25]);
        assert!(
            output_result
                .iter()
                .all(|demonstration| demonstration.is_finite())
        );
    }

    #[test]
    fn validates_lengths_before_writing() {
        let mut output_result = [7.0; 2];
        let mut output_empties: [f32; 0] = [];
        let mut fade = FadeCutoff::without_cutoff();
        assert_eq!(
            blend(
                &[0.0],
                &[],
                &mut output_result,
                audio_channel(1.0, 0.0),
                audio_channel(1.0, 0.0),
                &mut fade,
            ),
            Err(ErrorMix::LengthsOfInput)
        );
        assert_eq!(
            blend(
                &[0.0],
                &[0.0],
                &mut output_empties,
                audio_channel(1.0, 0.0),
                audio_channel(1.0, 0.0),
                &mut fade,
            ),
            Err(ErrorMix::LengthOfOutput)
        );
        assert_eq!(output_result, [7.0, 7.0]);
    }
}
