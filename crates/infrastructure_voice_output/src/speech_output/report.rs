//! What the voice counts of its work, for the diagnostics.

use application_layer::voice_port::{HoursSpeech, VoiceReport};
use infrastructure_speech::engine_reader;

use super::SpeechOutput;

impl VoiceReport for SpeechOutput {
    fn depth(&self) -> u64 {
        self.control_audio.depth()
    }

    fn blocks_of_speech(&self) -> (u64, u64) {
        engine_reader::blocks_of_speech(&self.engine)
    }

    fn hours_speech(&self) -> Vec<HoursSpeech> {
        engine_reader::hours_speech(&self.engine)
    }
}
