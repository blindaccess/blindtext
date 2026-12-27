//! Real espeak and manual mono transport; no device and no audible playback.

use std::error::Error;
use std::time::{Duration, Instant};

use application_layer::{AudioOutput, LearningAnnouncement, PresentHelpKeyboard, SpeechEngine};
use domain::{Language, NumberStyle, Profile, PunctuationLevel, StyleUppercase, Verbosity};
use ffi_espeak::PreparationEspeak;
use ffi_linux::count_reservations;
use infrastructure_audio::{ControlAudio, ProcessorAudio, ProducerAudio, create_stream_audio};
use infrastructure_speech::{ConfigurationEspeak, ControlSpeech, Espeak};
use infrastructure_wayland::{LearningKeyboard, StateLearning};

pub(super) type Outcome<T> = Result<T, Box<dyn Error>>;

pub(super) struct AudioLearning {
    engine: Espeak,
    pub(super) voice: ControlSpeech,
    pub(super) audio: ControlAudio,
    producer: ProducerAudio<256>,
    processor: ProcessorAudio<256>,
}

impl AudioLearning {
    pub(super) fn new_item() -> Outcome<Self> {
        let preparation = PreparationEspeak::new_instance()?;
        let engine = Espeak::make(preparation, ConfigurationEspeak::default())?;
        let voice = engine.control();
        let (audio, producer, processor) = create_stream_audio::<256>(4)?;
        Ok(Self {
            engine,
            voice,
            audio,
            producer,
            processor,
        })
    }

    pub(super) fn announce(
        &mut self,
        session: &mut LearningKeyboard<'_>,
        announcement: LearningAnnouncement<'_>,
    ) -> Outcome<()> {
        self.prepare_announcement(announcement)?;
        let upper_bound = Instant::now() + Duration::from_secs(4);
        let mut no_zero = false;
        let mut samples_totals = 0_usize;
        loop {
            require(Instant::now() < upper_bound, "aprendizaje.plazo_pcm")?;
            handle_measured(session)?;
            let mut input_entry = [0.0; 256];
            let audio_chunk = self.engine.synthesize(&mut input_entry)?;
            samples_totals += audio_chunk.samples;
            let samples = &input_entry[..audio_chunk.samples];
            require(
                samples.iter().all(|input_value| input_value.is_finite()),
                "aprendizaje.pcm_invalido",
            )?;
            no_zero |= samples.iter().any(|input_value| *input_value != 0.0);
            self.copy_contents(samples)?;
            if audio_chunk.completed_record {
                require(no_zero, "aprendizaje.anuncio_sin_pcm")?;
                println!("PCM comprobado: {samples_totals} muestras, finito y copia intacta");
                return Ok(());
            }
            if audio_chunk.samples == 0 {
                std::thread::park_timeout(Duration::from_millis(1));
            }
        }
    }

    fn prepare_announcement(&mut self, announcement: LearningAnnouncement<'_>) -> Outcome<()> {
        let mark = self
            .audio
            .current_item()
            .ok_or_else(|| failure("aprendizaje.sin_marca"))?;
        self.producer.prepare_generation(&mark)?;
        let mut space = [0_u8; 1024];
        PresentHelpKeyboard::execute(&mut self.engine, announcement, user_profile()?, &mut space)?;
        Ok(())
    }

    fn copy_contents(&mut self, input_entry: &[f32]) -> Outcome<()> {
        if input_entry.is_empty() {
            return Ok(());
        }
        require(
            self.producer.author(input_entry)? == input_entry.len(),
            "aprendizaje.anillo_lleno",
        )?;
        let mut output_result = [0.0; 256];
        let (summary, reservations) =
            count_reservations(|| self.processor.execute_processing(&mut output_result));
        require(
            reservations == 0 && summary.copied_items == input_entry.len(),
            "aprendizaje.copia_pcm",
        )?;
        require(
            summary.dropped_items == 0 && !summary.disconnected,
            "aprendizaje.perdida_pcm",
        )?;
        require(
            input_entry
                .iter()
                .zip(&output_result)
                .all(|(original, value_copy)| original.to_bits() == value_copy.to_bits()),
            "aprendizaje.pcm_modificado",
        )?;
        require(
            output_result[input_entry.len()..]
                .iter()
                .all(|input_value| *input_value == 0.0),
            "aprendizaje.resto_pcm",
        )
    }
}

#[allow(clippy::result_large_err)] // Control conserva causa y errores de cierre sin heap.
pub(super) fn handle_measured(session: &mut LearningKeyboard<'_>) -> Outcome<StateLearning> {
    let (outcome, reservations) =
        count_reservations(|| session.manage(Instant::now(), Duration::from_secs(2)));
    require(reservations == 0, "aprendizaje.control_reservo")?;
    Ok(outcome?)
}

pub(super) fn require(condition: bool, source_code: &'static str) -> Outcome<()> {
    if condition {
        Ok(())
    } else {
        Err(failure(source_code).into())
    }
}

fn user_profile() -> Outcome<Profile<'static>> {
    Ok(Profile {
        object_name: "aprendizaje privado",
        language: Language::new_item("es-AR")?,
        verbosity: Verbosity::Brief,
        level_score: PunctuationLevel::NothingSelected,
        style_uppercase: StyleUppercase::Nothing,
        style_numbers: NumberStyle::Words,
    })
}

pub(super) fn failure(source_code: &'static str) -> std::io::Error {
    std::io::Error::other(source_code)
}
