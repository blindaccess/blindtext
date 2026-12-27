//! Mixes, in a mono or stereo callback, two independent streams that are already bounded.

use std::collections::TryReserveError;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::audio_stream::{ErrorStreamAudio, ProcessorAudio, SummaryAudio};
use crate::mix::{ChannelMix, ErrorMix, FadeCutoff, blend, mix_mono, validate_channels_mono};

/// Configuration, allocation or mixing error of the mono or stereo processor.
#[derive(Debug, thiserror::Error)]
pub enum ErrorProcessorMix {
    #[error("audio.configuracion_mezcla")]
    Configuration,
    #[error("audio.buffer_mezcla_grande")]
    BufferGreaterToTheMaximum,
    #[error("audio.reserva_mezcla")]
    Reserve(#[source] TryReserveError),
    #[error("audio.mezcla")]
    Mix(ErrorMix),
}

impl From<ErrorMix> for ErrorProcessorMix {
    fn from(error: ErrorMix) -> Self {
        Self::Mix(error)
    }
}

/// Summary per source; the synthetic samples of the fade do not count as copied.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct SummaryMix {
    pub voice: SummaryAudio,
    pub sounds: SummaryAudio,
}

/// Mono or stereo processor for voice and sounds, with preallocated buffers.
///
/// Each processor keeps its own generation, cut and fade state. The callback mixes both outputs
/// without creating threads, allocating memory or blocking. Both sources must use the same sample
/// rate, agreed in the composition; it does not resample.
pub struct ProcessorMix<const N: usize> {
    voice: ProcessorAudio<N>,
    sounds: ProcessorAudio<N>,
    samples_speech: Vec<f32>,
    samples_sounds: Vec<f32>,
    channel_speech: ChannelMix,
    channel_sounds: ChannelMix,
    stereo: bool,
    errors_callback: Arc<AtomicU64>,
}

impl<const N: usize> ProcessorMix<N> {
    /// Creates the processor and allocates its two buffers outside the callback.
    ///
    /// `maximo` must be between one and 8192 samples. Both channels must have zero panning; their
    /// volumes were already validated by [`CanalMezcla::nuevo`].
    ///
    /// # Errors
    /// Returns an error for an invalid limit or panning, or if allocation fails.
    pub fn new_item(
        voice: ProcessorAudio<N>,
        sounds: ProcessorAudio<N>,
        greatest: usize,
        channel_speech: ChannelMix,
        channel_sounds: ChannelMix,
    ) -> Result<Self, ErrorProcessorMix> {
        Self::make(
            voice,
            sounds,
            greatest,
            channel_speech,
            channel_sounds,
            false,
        )
    }

    /// Creates the stereo processor; `maximo_cuadros` counts L/R pairs.
    ///
    /// # Errors
    /// Returns an error for a limit, or if allocation fails.
    pub fn new_stereo(
        voice: ProcessorAudio<N>,
        sounds: ProcessorAudio<N>,
        maximum_frames: usize,
        channel_speech: ChannelMix,
        channel_sounds: ChannelMix,
    ) -> Result<Self, ErrorProcessorMix> {
        Self::make(
            voice,
            sounds,
            maximum_frames,
            channel_speech,
            channel_sounds,
            true,
        )
    }

    fn make(
        voice: ProcessorAudio<N>,
        sounds: ProcessorAudio<N>,
        greatest: usize,
        channel_speech: ChannelMix,
        channel_sounds: ChannelMix,
        stereo: bool,
    ) -> Result<Self, ErrorProcessorMix> {
        if !(1..=8192).contains(&greatest) {
            return Err(ErrorProcessorMix::Configuration);
        }
        if !stereo {
            validate_channels_mono(channel_speech, channel_sounds)?;
        }

        let samples_speech = reserve_buffer(greatest)?;
        let samples_sounds = reserve_buffer(greatest)?;
        Ok(Self {
            voice,
            sounds,
            samples_speech,
            samples_sounds,
            channel_speech,
            channel_sounds,
            stereo,
            errors_callback: Arc::new(AtomicU64::new(0)),
        })
    }

    /// Capacity reserved per source in frames, also in stereo.
    #[must_use]
    pub fn maximum_frames(&self) -> usize {
        self.samples_speech.len()
    }

    /// Diagnostic total of callback failures; keeps the history across streams. The counter uses
    /// the modular arithmetic of `AtomicU64::fetch_add`.
    #[must_use]
    pub fn errors_callback(&self) -> u64 {
        self.errors_callback.load(Ordering::Relaxed)
    }

    /// Changes both controls, or applies neither if the mode does not support its panning.
    ///
    /// # Errors
    /// In mono, returns `PaneoNoMono` if either source has non-zero panning.
    pub fn establish_channels(
        &mut self,
        channel_speech: ChannelMix,
        channel_sounds: ChannelMix,
    ) -> Result<(), ErrorProcessorMix> {
        if !self.stereo {
            validate_channels_mono(channel_speech, channel_sounds)?;
        }
        self.channel_speech = channel_speech;
        self.channel_sounds = channel_sounds;
        Ok(())
    }

    /// Invalidates both sources after stopping the callback, keeping channels and buffers.
    /// # Errors
    /// Returns exhaustion if any source exhausted its generations; both are cleared anyway.
    pub fn discard_for_reconnection(&mut self) -> Result<usize, ErrorStreamAudio> {
        let voice = self.voice.discard_for_reconnection();
        let sounds = self.sounds.discard_for_reconnection();
        self.samples_speech.fill(0.0);
        self.samples_sounds.fill(0.0);
        voice.and_then(|voice| sounds.map(|sounds| voice.saturating_add(sounds)))
    }

    /// Callback path: keeps the summary only if the whole mix was valid. On error it silences the
    /// full output and publishes a failure, without allocating or blocking. Returns `None` and
    /// leaves the diagnostic available in `errores_callback`.
    #[must_use]
    pub fn process_callback(&mut self, output_result: &mut [f32]) -> Option<SummaryMix> {
        if let Ok(summary) = self.execute_processing(output_result) {
            Some(summary)
        } else {
            silence_error_callback(output_result, &self.errors_callback);
            None
        }
    }

    /// Processes and sums both sources; in stereo the output contains L/R pairs.
    ///
    /// # Errors
    /// Returns an error if the length exceeds the maximum or the mix fails.
    pub fn execute_processing(
        &mut self,
        output_result: &mut [f32],
    ) -> Result<SummaryMix, ErrorProcessorMix> {
        output_result.fill(0.0);
        if self.stereo && !output_result.len().is_multiple_of(2) {
            return Err(ErrorMix::LengthOfOutput.into());
        }
        let pictures = if self.stereo {
            output_result.len() / 2
        } else {
            output_result.len()
        };
        if pictures > self.samples_speech.len() {
            return Err(ErrorProcessorMix::BufferGreaterToTheMaximum);
        }

        let summary_speech = self
            .voice
            .process_and_notify(&mut self.samples_speech[..pictures]);
        let summary_sounds = self
            .sounds
            .process_and_notify(&mut self.samples_sounds[..pictures]);
        if self.stereo {
            // The sources have already applied their ramp: here the additional gain is one.
            let mut fade = FadeCutoff::without_cutoff();
            blend(
                &self.samples_speech[..pictures],
                &self.samples_sounds[..pictures],
                output_result,
                self.channel_speech,
                self.channel_sounds,
                &mut fade,
            )?;
        } else {
            mix_mono(
                &self.samples_speech[..pictures],
                &self.samples_sounds[..pictures],
                output_result,
                self.channel_speech,
                self.channel_sounds,
            )?;
        }
        Ok(SummaryMix {
            voice: summary_speech,
            sounds: summary_sounds,
        })
    }
}

#[cfg(target_os = "linux")]
impl<const N: usize> ffi_pipewire::ProcessAudio for ProcessorMix<N> {
    fn execute_processing(&mut self, output_result: &mut [f32]) {
        let _summary = self.process_callback(output_result);
    }

    fn channels(&self) -> u8 {
        if self.stereo { 2 } else { 1 }
    }

    fn maximum_frames(&self) -> usize {
        ProcessorMix::maximum_frames(self)
    }

    fn counter_errors_callback(&self) -> Option<Arc<AtomicU64>> {
        Some(Arc::clone(&self.errors_callback))
    }
}

fn silence_error_callback(output_result: &mut [f32], counter: &AtomicU64) {
    // The mix may have written a prefix before returning Err: invalidate everything.
    output_result.fill(0.0);
    counter.fetch_add(1, Ordering::Relaxed);
}

fn reserve_buffer(greatest: usize) -> Result<Vec<f32>, ErrorProcessorMix> {
    let mut samples = Vec::new();
    samples
        .try_reserve_exact(greatest)
        .map_err(ErrorProcessorMix::Reserve)?;
    samples.resize(greatest, 0.0);
    Ok(samples)
}

#[cfg(test)]
mod test_suite {
    #![allow(clippy::unwrap_used)]

    use super::{ErrorProcessorMix, ProcessorMix, SummaryMix};
    use crate::audio_stream::{ControlAudio, ErrorStreamAudio, create_stream_audio};
    use crate::mix::{ChannelMix, ErrorMix, mix_mono};
    use application_layer::AudioOutput;

    fn audio_channel(volume: f32, panning: f32) -> ChannelMix {
        ChannelMix::new_item(volume, panning).unwrap()
    }

    fn prepare<const N: usize>(
        control: &ControlAudio,
        producer: &mut crate::audio_stream::ProducerAudio<N>,
        samples: &[f32],
    ) {
        producer
            .prepare_generation(&control.current_item().unwrap())
            .unwrap();
        assert_eq!(producer.author(samples), Ok(samples.len()));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn mono_and_stereo_callbacks_preserve_audio_and_do_not_publish_failures() {
        for stereo in [false, true] {
            let (control_speech, mut producer_speech, voice) = create_stream_audio::<2>(2).unwrap();
            let (control_sounds, mut producer_sounds, sounds) =
                create_stream_audio::<2>(2).unwrap();
            prepare(&control_speech, &mut producer_speech, &[0.5, 0.5]);
            prepare(&control_sounds, &mut producer_sounds, &[0.25, 0.25]);
            let mut mix = ProcessorMix::make(
                voice,
                sounds,
                2,
                audio_channel(1.0, 0.0),
                audio_channel(1.0, 0.0),
                stereo,
            )
            .unwrap();
            let mut output_result = vec![9.0; if stereo { 4 } else { 2 }];
            ffi_pipewire::ProcessAudio::execute_processing(&mut mix, &mut output_result);
            // Current linear balance: zero panning keeps gain one per side.
            assert!(
                output_result
                    .iter()
                    .all(|input_value| input_value.to_bits() == 0.75_f32.to_bits())
            );
            assert_eq!(mix.errors_callback(), 0);
            assert_eq!(ffi_pipewire::ProcessAudio::maximum_frames(&mix), 2);
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn callback_limit_and_mix_error_silence_and_publish_once() {
        let (_, _, voice) = create_stream_audio::<2>(2).unwrap();
        let (_, _, sounds) = create_stream_audio::<2>(2).unwrap();
        let mut mix = ProcessorMix::new_stereo(
            voice,
            sounds,
            2,
            audio_channel(1.0, 0.0),
            audio_channel(1.0, 0.0),
        )
        .unwrap();
        let counter = ffi_pipewire::ProcessAudio::counter_errors_callback(&mix).unwrap();
        let mut overlarge = [9.0; 6];
        ffi_pipewire::ProcessAudio::execute_processing(&mut mix, &mut overlarge);
        assert_eq!(overlarge, [0.0; 6]);
        assert_eq!(counter.load(std::sync::atomic::Ordering::Relaxed), 1);
        let mut odd = [9.0; 3];
        ffi_pipewire::ProcessAudio::execute_processing(&mut mix, &mut odd);
        assert_eq!(odd, [0.0; 3]);
        assert_eq!(counter.load(std::sync::atomic::Ordering::Relaxed), 2);
        assert_eq!(mix.errors_callback(), 2);
    }

    #[test]
    fn mixes_speech_and_sounds_with_finite_limiter_output() {
        let (control_speech, mut producer_speech, voice) = create_stream_audio::<2>(2).unwrap();
        let (control_sounds, mut producer_sounds, sounds) = create_stream_audio::<2>(2).unwrap();
        prepare(&control_speech, &mut producer_speech, &[0.75, -0.75]);
        prepare(&control_sounds, &mut producer_sounds, &[0.75, -0.75]);
        let mut mix = ProcessorMix::new_item(
            voice,
            sounds,
            2,
            audio_channel(1.0, 0.0),
            audio_channel(1.0, 0.0),
        )
        .unwrap();
        let mut output_result = [0.0; 2];
        let summary = mix.execute_processing(&mut output_result).unwrap();
        assert_eq!(output_result, [1.0, -1.0]);
        assert_eq!(summary.voice.copied_items, 2);
        assert_eq!(summary.sounds.copied_items, 2);
    }

    #[test]
    fn voice_cutoff_preserves_sounds_and_their_independent_fade() {
        let (control_speech, mut producer_speech, voice) = create_stream_audio::<2>(2).unwrap();
        let voice = voice.with_fade_cutoff(3).unwrap();
        let (control_sounds, mut producer_sounds, sounds) = create_stream_audio::<2>(2).unwrap();
        prepare(&control_speech, &mut producer_speech, &[0.5, 0.25]);
        prepare(&control_sounds, &mut producer_sounds, &[0.25, 0.25]);
        let mut mix = ProcessorMix::new_item(
            voice,
            sounds,
            2,
            audio_channel(1.0, 0.0),
            audio_channel(1.0, 0.0),
        )
        .unwrap();

        let mut first_entry = [0.0; 1];
        mix.execute_processing(&mut first_entry).unwrap();
        assert_eq!(first_entry, [0.75]);
        let new_instance = control_speech.cut_off().unwrap();
        producer_speech.prepare_generation(&new_instance).unwrap();
        producer_speech.author(&[0.5]).unwrap();
        let current_sounds = control_sounds.current_item().unwrap();
        producer_sounds.prepare_generation(&current_sounds).unwrap();
        producer_sounds.author(&[0.25, 0.25]).unwrap();

        let mut second_entry = [0.0; 1];
        let summary = mix.execute_processing(&mut second_entry).unwrap();
        assert_eq!(second_entry, [0.75]);
        assert_eq!(summary.voice.copied_items, 0);
        assert_eq!(summary.sounds.copied_items, 1);
        assert_eq!(summary.sounds.dropped_items, 0);

        let mut third_item = [0.0; 1];
        mix.execute_processing(&mut third_item).unwrap();
        assert_eq!(third_item, [0.5]);

        let mut fourth = [0.0; 1];
        let summary = mix.execute_processing(&mut fourth).unwrap();
        assert_eq!(fourth, [0.25]);
        assert_eq!(summary.voice.copied_items, 0);
        assert_eq!(summary.voice.dropped_items, 0);
        assert_eq!(summary.sounds.copied_items, 1);
        producer_sounds.author(&[0.25]).unwrap();
        let mut fifth = [0.0; 1];
        let summary = mix.execute_processing(&mut fifth).unwrap();
        assert_eq!(fifth, [0.25]);
        assert_eq!(summary.voice.copied_items, 1);
        assert_eq!(summary.voice.dropped_items, 1);
        assert_eq!(summary.sounds.copied_items, 1);
    }

    #[test]
    fn setting_channels_mutes_per_source_from_next_frame() {
        let (control_speech, mut producer_speech, voice) = create_stream_audio::<2>(2).unwrap();
        let (control_sounds, mut producer_sounds, sounds) = create_stream_audio::<2>(2).unwrap();
        prepare(&control_speech, &mut producer_speech, &[0.25]);
        prepare(&control_sounds, &mut producer_sounds, &[0.5]);
        let mut mix = ProcessorMix::new_item(
            voice,
            sounds,
            2,
            audio_channel(1.0, 0.0),
            audio_channel(1.0, 0.0),
        )
        .unwrap();
        let mut first_entry = [0.0; 1];
        mix.execute_processing(&mut first_entry).unwrap();
        assert_eq!(first_entry, [0.75]);

        mix.establish_channels(audio_channel(0.0, 0.0), audio_channel(1.0, 0.0))
            .unwrap();
        producer_speech.author(&[0.25]).unwrap();
        producer_sounds.author(&[0.5]).unwrap();

        let mut output_result = [0.0; 1];
        mix.execute_processing(&mut output_result).unwrap();
        assert_eq!(output_result, [0.5]);
    }

    #[test]
    fn empty_output_does_not_advance_or_consume_oversized_buffer() {
        let (control_speech, mut producer_speech, voice) = create_stream_audio::<2>(2).unwrap();
        let (control_sounds, mut producer_sounds, sounds) = create_stream_audio::<2>(2).unwrap();
        prepare(&control_speech, &mut producer_speech, &[0.25, 0.5]);
        prepare(&control_sounds, &mut producer_sounds, &[0.25, 0.5]);
        let mut mix = ProcessorMix::new_item(
            voice,
            sounds,
            2,
            audio_channel(1.0, 0.0),
            audio_channel(1.0, 0.0),
        )
        .unwrap();
        assert_eq!(
            mix.execute_processing(&mut []).unwrap(),
            SummaryMix::default()
        );
        let mut large = [9.0; 3];
        assert!(matches!(
            mix.execute_processing(&mut large),
            Err(ErrorProcessorMix::BufferGreaterToTheMaximum)
        ));
        assert_eq!(large, [0.0; 3]);
        let mut validates = [0.0; 2];
        let summary = mix.execute_processing(&mut validates).unwrap();
        assert_eq!(validates, [0.5, 1.0]);
        assert_eq!(summary.voice.copied_items, 2);
        assert_eq!(summary.sounds.copied_items, 2);
    }

    #[test]
    fn validates_pan_and_limit_before_reserving_then_updates_both_or_neither() {
        let (_, _, voice) = create_stream_audio::<2>(1).unwrap();
        let (_, _, sounds) = create_stream_audio::<2>(1).unwrap();
        assert!(matches!(
            ProcessorMix::new_item(
                voice,
                sounds,
                0,
                audio_channel(1.0, 0.0),
                audio_channel(1.0, 0.0)
            ),
            Err(ErrorProcessorMix::Configuration)
        ));

        let (_, _, voice) = create_stream_audio::<2>(1).unwrap();
        let (_, _, sounds) = create_stream_audio::<2>(1).unwrap();
        assert!(matches!(
            ProcessorMix::new_item(
                voice,
                sounds,
                8193,
                audio_channel(1.0, 0.0),
                audio_channel(1.0, 0.0)
            ),
            Err(ErrorProcessorMix::Configuration)
        ));

        let (_, _, voice) = create_stream_audio::<2>(1).unwrap();
        let (_, _, sounds) = create_stream_audio::<2>(1).unwrap();
        assert!(matches!(
            ProcessorMix::new_item(
                voice,
                sounds,
                2,
                audio_channel(1.0, 0.5),
                audio_channel(1.0, 0.0)
            ),
            Err(ErrorProcessorMix::Mix(ErrorMix::PanningNoMono))
        ));

        let (control_speech, mut producer_speech, voice) = create_stream_audio::<2>(1).unwrap();
        let (control_sounds, mut producer_sounds, sounds) = create_stream_audio::<2>(1).unwrap();
        prepare(&control_speech, &mut producer_speech, &[0.5]);
        prepare(&control_sounds, &mut producer_sounds, &[0.25]);
        let mut mix = ProcessorMix::new_item(
            voice,
            sounds,
            2,
            audio_channel(0.5, 0.0),
            audio_channel(0.5, 0.0),
        )
        .unwrap();
        assert!(matches!(
            mix.establish_channels(audio_channel(0.0, 0.0), audio_channel(0.5, -0.5)),
            Err(ErrorProcessorMix::Mix(ErrorMix::PanningNoMono))
        ));
        let mut output_result = [0.0; 1];
        mix.execute_processing(&mut output_result).unwrap();
        assert_eq!(output_result, [0.375]);
    }

    #[test]
    fn helper_reports_nan_and_mismatches_without_nonfinite_values() {
        let mut output_result = [9.0; 2];
        assert_eq!(
            mix_mono(
                &[f32::NAN, f32::MAX],
                &[0.25, 0.5],
                &mut output_result,
                audio_channel(1.0, 0.0),
                audio_channel(1.0, 0.0),
            ),
            Err(ErrorMix::SampleNoFinite)
        );
        assert_eq!(output_result, [0.25, 1.0]);
        assert!(
            output_result
                .iter()
                .all(|demonstration| demonstration.is_finite())
        );

        assert_eq!(
            mix_mono(
                &[0.25],
                &[],
                &mut output_result,
                audio_channel(1.0, 0.0),
                audio_channel(1.0, 0.0),
            ),
            Err(ErrorMix::LengthsOfInput)
        );
        assert_eq!(
            mix_mono(
                &[0.25],
                &[0.25],
                &mut output_result,
                audio_channel(1.0, 0.0),
                audio_channel(1.0, 0.0),
            ),
            Err(ErrorMix::LengthOfOutput)
        );
    }

    #[test]
    fn pan_separates_sources_and_channel_changes_do_not_consume_samples() {
        let (control_speech, mut producer_speech, voice) = create_stream_audio::<2>(2).unwrap();
        let (control_sounds, mut producer_sounds, sounds) = create_stream_audio::<2>(2).unwrap();
        prepare(&control_speech, &mut producer_speech, &[0.5, 0.25]);
        prepare(&control_sounds, &mut producer_sounds, &[0.25, 0.5]);
        let mut mix = ProcessorMix::new_stereo(
            voice,
            sounds,
            2,
            audio_channel(1.0, -1.0),
            audio_channel(1.0, 1.0),
        )
        .unwrap();
        let mut first_entry = [0.0; 2];
        mix.execute_processing(&mut first_entry).unwrap();
        assert_eq!(first_entry, [0.5, 0.25]);

        mix.establish_channels(audio_channel(0.0, 0.0), audio_channel(1.0, 1.0))
            .unwrap();
        let mut second_entry = [0.0; 2];
        let summary = mix.execute_processing(&mut second_entry).unwrap();
        assert_eq!(second_entry, [0.0, 0.5]);
        assert_eq!(summary.voice.copied_items, 1);
        assert_eq!(summary.sounds.copied_items, 1);
    }

    #[test]
    fn center_pan_sums_and_clamps_both_sides() {
        let (control_speech, mut producer_speech, voice) = create_stream_audio::<2>(2).unwrap();
        let (control_sounds, mut producer_sounds, sounds) = create_stream_audio::<2>(2).unwrap();
        prepare(&control_speech, &mut producer_speech, &[0.75, -0.75]);
        prepare(&control_sounds, &mut producer_sounds, &[0.75, -0.75]);
        let mut mix = ProcessorMix::new_stereo(
            voice,
            sounds,
            2,
            audio_channel(1.0, 0.0),
            audio_channel(1.0, 0.0),
        )
        .unwrap();
        let mut output_result = [0.0; 4];
        mix.execute_processing(&mut output_result).unwrap();
        assert_eq!(output_result, [1.0, 1.0, -1.0, -1.0]);
    }

    #[test]
    fn parity_limit_and_empty_output_do_not_consume_sources() {
        let (control_speech, mut producer_speech, voice) = create_stream_audio::<2>(2).unwrap();
        let (control_sounds, mut producer_sounds, sounds) = create_stream_audio::<2>(2).unwrap();
        prepare(&control_speech, &mut producer_speech, &[0.25, 0.5]);
        prepare(&control_sounds, &mut producer_sounds, &[0.25, 0.5]);
        let mut mix = ProcessorMix::new_stereo(
            voice,
            sounds,
            2,
            audio_channel(1.0, 0.0),
            audio_channel(1.0, 0.0),
        )
        .unwrap();
        assert_eq!(
            mix.execute_processing(&mut []).unwrap(),
            SummaryMix::default()
        );
        let mut odd = [9.0; 3];
        assert!(matches!(
            mix.execute_processing(&mut odd),
            Err(ErrorProcessorMix::Mix(ErrorMix::LengthOfOutput))
        ));
        assert_eq!(odd, [0.0; 3]);
        let mut large = [9.0; 6];
        assert!(matches!(
            mix.execute_processing(&mut large),
            Err(ErrorProcessorMix::BufferGreaterToTheMaximum)
        ));
        assert_eq!(large, [0.0; 6]);
        let mut validates = [0.0; 4];
        let summary = mix.execute_processing(&mut validates).unwrap();
        assert_eq!(validates, [0.5, 0.5, 1.0, 1.0]);
        assert_eq!(summary.voice.copied_items, 2);
        assert_eq!(summary.sounds.copied_items, 2);
    }

    #[test]
    fn cutoff_uses_source_fade_without_applying_another_fade() {
        let (control_speech, mut producer_speech, voice) = create_stream_audio::<2>(2).unwrap();
        let voice = voice.with_fade_cutoff(3).unwrap();
        let (control_sounds, mut producer_sounds, sounds) = create_stream_audio::<2>(2).unwrap();
        prepare(&control_speech, &mut producer_speech, &[0.5, 0.25]);
        prepare(&control_sounds, &mut producer_sounds, &[0.25, 0.25]);
        let mut mix = ProcessorMix::new_stereo(
            voice,
            sounds,
            2,
            audio_channel(1.0, 0.0),
            audio_channel(1.0, 0.0),
        )
        .unwrap();
        let mut first_entry = [0.0; 2];
        mix.execute_processing(&mut first_entry).unwrap();
        assert_eq!(first_entry, [0.75, 0.75]);
        let new_instance = control_speech.cut_off().unwrap();
        producer_speech.prepare_generation(&new_instance).unwrap();
        producer_speech.author(&[0.5]).unwrap();
        producer_sounds.author(&[0.25, 0.25]).unwrap();
        let mut output_result = [0.0; 2];
        let summary = mix.execute_processing(&mut output_result).unwrap();
        assert_eq!(output_result, [0.75, 0.75]);
        mix.execute_processing(&mut output_result).unwrap();
        assert_eq!(output_result, [0.5, 0.5]);
        mix.execute_processing(&mut output_result).unwrap();
        assert_eq!(output_result, [0.25, 0.25]);
        assert_eq!(summary.voice.copied_items, 0);
        assert_eq!(summary.sounds.copied_items, 1);
    }
    #[test]
    fn reconnection_invalidates_both_sources_and_preserves_panning() {
        let (control_speech, mut producer_speech, voice) = create_stream_audio::<2>(2).unwrap();
        let (control_sounds, mut producer_sounds, sounds) = create_stream_audio::<2>(2).unwrap();
        prepare(&control_speech, &mut producer_speech, &[0.5, 0.5]);
        prepare(&control_sounds, &mut producer_sounds, &[0.25, 0.25]);
        let mut mix = ProcessorMix::new_stereo(
            voice,
            sounds,
            2,
            audio_channel(1.0, -1.0),
            audio_channel(1.0, 1.0),
        )
        .unwrap();
        let mut output_result = [0.0; 2];
        mix.execute_processing(&mut output_result).unwrap();
        assert_eq!(output_result, [0.5, 0.25]);
        assert_eq!(mix.discard_for_reconnection(), Ok(2));
        assert_eq!(
            producer_speech.author(&[0.75]),
            Err(ErrorStreamAudio::GenerationObsolete)
        );
        assert_eq!(
            producer_sounds.author(&[0.125]),
            Err(ErrorStreamAudio::GenerationObsolete)
        );
        mix.execute_processing(&mut output_result).unwrap();
        assert_eq!(output_result, [0.0, 0.0]);
        prepare(&control_speech, &mut producer_speech, &[0.75]);
        prepare(&control_sounds, &mut producer_sounds, &[0.125]);
        mix.execute_processing(&mut output_result).unwrap();
        assert_eq!(output_result, [0.75, 0.125]);
    }
}
