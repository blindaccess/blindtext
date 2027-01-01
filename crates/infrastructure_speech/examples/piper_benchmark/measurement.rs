//! Measures the real path of the encoder and of the segment stream, without an audio device.

use std::error::Error;
use std::num::{NonZeroU8, NonZeroUsize};
use std::time::{Duration, Instant};

use concurrency::CounterGeneration;
use domain::DanielaDuration;
use ffi_onnxruntime::EnvironmentOnnx;
use infrastructure_speech::piper::{
    AcceptancePcmPiper, AreaEncodingPiper, ConfigurationPiper, DecoderPiper, EncoderPiper,
    ErrorEncoderPiper, ErrorStreamPiper, PacePiper, StateStreamPiper, StreamSegmentsPiper,
    ValidityPiper, warm_daniela,
};

use super::accelerator::AcceleratorDaniela;
use super::model::ModelProbe;

const CAPACITY_IDS: usize = 4096;
/// More frames than the phrase of the rehearsal has, the same ones as in the reader.
const REHEARSAL_FRAMES: NonZeroUsize = NonZeroUsize::MIN.saturating_add(127);
/// Level under which a sample is not voice, as the stream trims it.
const SILENCE: f32 = 0.003;

pub(super) struct ProfileMeasurement {
    pub(super) threads_intra: NonZeroU8,
    pub(super) ceiling: NonZeroUsize,
    pub(super) margin: usize,
    pub(super) duration: DanielaDuration,
}

#[derive(Debug, thiserror::Error)]
pub(super) enum ErrorMeasurement {
    #[error(transparent)]
    Encoder(#[from] ErrorEncoderPiper),
    #[error(transparent)]
    Stream(#[from] ErrorStreamPiper),
    #[error("El flujo de la medición se interrumpió: {0:?}")]
    StreamInterrupted(StateStreamPiper),
    #[error("El flujo terminó sin entregar PCM con voz")]
    WithoutPcm,
    #[error("El reposo terminó sin ningún latido")]
    NoHeartbeat,
}

#[derive(Debug)]
pub(super) struct MeasurementPiper {
    pub(super) first_pcm: Duration,
    pub(super) gap: Duration,
    pub(super) total: Duration,
    pub(super) samples: usize,
}

pub(super) struct MeterPiper<'model> {
    serializer: EncoderPiper<'model>,
    message_decoder: DecoderPiper<'model>,
    configuration: &'model ConfigurationPiper,
    duration: DanielaDuration,
    pace: PacePiper,
    generations: CounterGeneration,
    ids: Vec<i64>,
    space_decoding: Vec<f32>,
}

/// Plays the audio on the clock of the voice, without a device.
struct ReceiverPcm {
    frequency_hz: u32,
    duration: DanielaDuration,
    first_pcm: Option<Instant>,
    gap: Duration,
    samples: usize,
    sounded: bool,
}

impl<'model> MeterPiper<'model> {
    pub(super) fn new(
        environment: &'model EnvironmentOnnx<'_>,
        (model_encoder, model_decoder): (&'model ModelProbe, &'model ModelProbe),
        configuration: &'model ConfigurationPiper,
        user_profile: &ProfileMeasurement,
        accelerator: Option<&AcceleratorDaniela>,
    ) -> Result<Self, Box<dyn Error>> {
        let margin = user_profile.margin;
        // The reader opens the models of a device in this same way.
        let (serializer, message_decoder) = if let Some(accelerator) = accelerator {
            let models = (model_encoder.bytes(), model_decoder.bytes());
            accelerator.open(environment, models, configuration, margin)?
        } else {
            let (encoder, decoder) = (
                model_encoder.session(environment)?,
                model_decoder.session(environment)?,
            );
            (
                EncoderPiper::from_session(encoder, configuration)?,
                DecoderPiper::from_session_daniela(decoder, margin)?,
            )
        };
        let (duration, ceiling) = (user_profile.duration, user_profile.ceiling);
        // the rehearsal decodes its whole phrase at once, however short the pieces of the profile are
        let widest = ceiling.max(REHEARSAL_FRAMES);
        let mut space_decoding = vec![0.0; message_decoder.capacity_area(widest)?];
        let mut ids = vec![0; CAPACITY_IDS];
        let mut area = AreaEncodingPiper::new(&mut ids);
        let cost = warm_daniela(
            &serializer,
            &message_decoder,
            &mut area,
            &mut space_decoding,
        )?;
        Ok(Self {
            serializer,
            message_decoder,
            configuration,
            duration,
            pace: PacePiper::new(configuration.frequency_hz(), duration, ceiling, cost),
            generations: CounterGeneration::new(),
            ids,
            space_decoding,
        })
    }

    pub(super) fn measure(&mut self, phonemes: &str) -> Result<MeasurementPiper, ErrorMeasurement> {
        let validity = ValidityPiper::of_order(&self.generations, self.generations.current());
        let frequency_hz = self.configuration.frequency_hz();
        let mut receiver = ReceiverPcm::new(frequency_hz, self.duration);
        let mut area = AreaEncodingPiper::new(&mut self.ids);

        let startup_state = Instant::now();
        let latent = self.serializer.serialize(phonemes, &mut area)?;
        let (mut audio_stream, _cancellation) = StreamSegmentsPiper::new(
            &self.message_decoder,
            &latent,
            self.pace,
            Duration::ZERO,
            validity,
        )?;
        loop {
            let current_status = audio_stream.emit_next(&mut self.space_decoding, |pcm, _| {
                receiver.approve(Instant::now(), pcm)
            })?;
            match current_status {
                StateStreamPiper::Emitted(_) => (),
                StateStreamPiper::Completed => break,
                other_item => return Err(ErrorMeasurement::StreamInterrupted(other_item)),
            }
        }
        self.pace = audio_stream.pace();
        let total = startup_state.elapsed();
        receiver.outcome(startup_state, total)
    }
}

impl ReceiverPcm {
    const fn new(frequency_hz: u32, duration: DanielaDuration) -> Self {
        Self {
            frequency_hz,
            duration,
            first_pcm: None,
            gap: Duration::ZERO,
            samples: 0,
            sounded: false,
        }
    }

    // The audio plays from its first delivery and stops while nothing is left.
    fn approve(&mut self, currently: Instant, pcm: &[f32]) -> AcceptancePcmPiper {
        self.sounded |= pcm.iter().any(|sample| sample.abs() > SILENCE);
        let first_element = *self.first_pcm.get_or_insert(currently);
        let elapsed = currently.duration_since(first_element);
        self.gap += elapsed.saturating_sub(self.gap + self.produced());
        self.samples += pcm.len();
        AcceptancePcmPiper::Queued {
            audio_pending: (self.gap + self.produced()).saturating_sub(elapsed),
        }
    }

    // Length of the audio received so far, after changing its duration.
    fn produced(&self) -> Duration {
        let nanos = self.samples as u128 * u128::from(self.duration.percentage()) * 10_000_000
            / u128::from(self.frequency_hz);
        Duration::from_nanos_u128(nanos)
    }

    fn outcome(
        self,
        startup_state: Instant,
        total: Duration,
    ) -> Result<MeasurementPiper, ErrorMeasurement> {
        let first_element = self
            .first_pcm
            .filter(|_| self.sounded)
            .ok_or(ErrorMeasurement::WithoutPcm)?;
        Ok(MeasurementPiper {
            first_pcm: first_element.duration_since(startup_state),
            gap: self.gap,
            total,
            samples: self.samples,
        })
    }
}

#[cfg(test)]
mod test_suite {
    use super::{AcceptancePcmPiper, DanielaDuration, Duration, Instant, ReceiverPcm};

    // The clock stops at 220 ms without audio and goes on with the delivery at 370 ms.
    #[test]
    fn elapsed_time_starts_at_first_delivery_and_stops_without_audio() {
        let startup_state = Instant::now();
        let mut receiver = ReceiverPcm::new(1_000, DanielaDuration::default());
        for (clock_ms, pending_ms) in [(20, 100), (70, 150), (370, 100), (370, 200)] {
            let clock = startup_state + Duration::from_millis(clock_ms);
            assert_eq!(
                receiver.approve(clock, &[0.5; 100]),
                AcceptancePcmPiper::Queued {
                    audio_pending: Duration::from_millis(pending_ms),
                }
            );
        }
        let total = Duration::from_millis(371);
        let Ok(measurement) = receiver.outcome(startup_state, total) else {
            panic!("faltó la medición del PCM recibido");
        };
        assert_eq!(measurement.first_pcm, Duration::from_millis(20));
        assert_eq!(measurement.gap, Duration::from_millis(150));
        assert_eq!(measurement.total, total);
        assert_eq!(measurement.samples, 400);
    }

    // The frame that a silent phrase keeps does not give a time of first voice.
    #[test]
    fn a_silent_phrase_is_not_measured() {
        let start = Instant::now();
        let mut receiver = ReceiverPcm::new(1_000, DanielaDuration::default());
        receiver.approve(start, &[0.0; 256]);
        receiver.approve(start, &[0.001; 256]);
        assert!(receiver.outcome(start, Duration::ZERO).is_err());
    }
}
