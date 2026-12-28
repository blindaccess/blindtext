//! Changes to the next voice with a key. The reader starts again with it, and the voice says its
//! own name.

use std::error::Error;
use std::fmt::Write as _;

use domain::{PreferenceValue, ReaderVoice, VoiceValue};

use super::ReaderLoop;
use crate::voices::{NextVoice, next_voice, shelf};

/// The voice that speaks and the one where the key is.
#[derive(Clone, Copy, Default)]
pub(in super::super) struct VoiceChoice {
    pub speaking: ReaderVoice,
    /// The last one that was told, which may be a voice that is not whole.
    pub told: ReaderVoice,
    /// The reader has to start again with the voice that was saved.
    pub saved: bool,
}

impl VoiceChoice {
    pub(in super::super) const fn starting(voice: ReaderVoice) -> Self {
        Self {
            speaking: voice,
            told: voice,
            saved: false,
        }
    }
}

impl ReaderLoop {
    /// Looks for the voices again, so that one that has just been downloaded is there.
    pub(super) fn choose_next_voice(&mut self) -> Result<(), Box<dyn Error>> {
        let language = self.voice.language();
        let speaking = self.commands.voice.speaking;
        match next_voice(&shelf(), &self.commands.voice.told, language) {
            None => self.answer_voice(messages::voices::no_other(language)),
            Some(NextVoice::Incomplete(voice, text)) => {
                self.commands.voice.told = voice;
                self.answer_voice(&text)
            }
            Some(NextVoice::Whole(voice)) => {
                self.commands.voice.told = voice;
                if voice == speaking {
                    return self.answer_voice(&messages::voices::chosen(&voice, language));
                }
                if save(voice) {
                    self.commands.voice.saved = true;
                    return Ok(());
                }
                self.answer_voice(messages::voices::not_saved(language))
            }
        }
    }

    // Say the answer in the place of whatever sounds.
    fn answer_voice(&mut self, text: &str) -> Result<(), Box<dyn Error>> {
        let cause = self.origin_state.of_source(self.indicator.now_ns());
        self.phrase.clear();
        let _ = self.phrase.write_str(text);
        self.say_response_command(cause)
    }
}

// Write the preference, which the reader reads when it starts again.
fn save(voice: ReaderVoice) -> bool {
    let value = PreferenceValue::Speech(VoiceValue::Engine(voice));
    infrastructure_config::path_of_environment()
        .is_some_and(|path| infrastructure_config::put_in_file(&path, value).is_ok())
}
