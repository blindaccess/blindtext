//! Changes to the next voice with a key. The reader starts again with it, and the voice says its
//! own name.
//!
//! The folder is read on another thread: a voice that has just been downloaded may take seconds to
//! be unpacked, and the keys and the rest of the speech do not wait for it.

use std::error::Error;
use std::fmt::Write as _;
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::thread;

use domain::{PreferenceValue, ReaderVoice, VoiceValue};
use infrastructure_speech::voice_folder::VoiceShelf;
use messages::command_notice::CommandNotice;

use super::ReaderLoop;
use crate::voices::{NextVoice, next_voice, same_voice, shelf};

/// The voice that speaks and the one where the key is.
#[derive(Default)]
pub(in super::super) struct VoiceChoice {
    speaking: ReaderVoice,
    /// The last one that was told, which may be a voice that is not whole.
    told: ReaderVoice,
    /// The reader has to start again with the voice that was saved.
    pub saved: bool,
    /// A diagnostic measures one voice, and does not touch the preferences of the user.
    is_fixed: bool,
    search: Option<Search>,
}

impl VoiceChoice {
    pub(in super::super) fn starting(voice: ReaderVoice) -> Self {
        Self {
            speaking: voice,
            told: voice,
            ..Self::default()
        }
    }
}

/// The voices of the folder, which come from another thread.
struct Search(Receiver<VoiceShelf>);

impl Search {
    // Look on another thread, which wakes this one when it ends.
    fn start(look: impl FnOnce() -> VoiceShelf + Send + 'static) -> Option<Self> {
        let (sender, receiver) = sync_channel(1);
        let reader = thread::current();
        let look = move || {
            let _ = sender.send(look());
            reader.unpark();
        };
        let spawned = thread::Builder::new()
            .name("blindtext-voices".into())
            .spawn(look);
        spawned.ok().map(|_| Self(receiver))
    }
}

impl ReaderLoop {
    /// Keeps the voice of a diagnostic for all of it.
    pub(in crate::screen_reader) const fn with_fixed_voice(mut self, is_fixed: bool) -> Self {
        self.commands.voice.is_fixed = is_fixed;
        self
    }

    /// Looks for the voices again, so that one that has just been downloaded is there.
    pub(super) fn choose_next_voice(&mut self) -> Result<(), Box<dyn Error>> {
        let language = self.voice.language();
        if self.commands.voice.is_fixed {
            return self.answer_voice(messages::voices::not_in_a_diagnostic(language));
        }
        if self.commands.voice.search.is_some() {
            return self.answer_voice(messages::voices::still_looking(language));
        }
        self.commands.voice.search = Search::start(shelf);
        if self.commands.voice.search.is_none() {
            return self.say_command_notice(CommandNotice::Unavailable);
        }
        Ok(())
    }

    /// Goes to the next voice once the folder has been read.
    pub(in super::super) fn advance_voice_choice(&mut self) -> Result<(), Box<dyn Error>> {
        let Some(Search(found)) = &self.commands.voice.search else {
            return Ok(());
        };
        let found = match found.try_recv() {
            Ok(voices) => Some(voices),
            Err(TryRecvError::Empty) => return Ok(()),
            Err(TryRecvError::Disconnected) => None,
        };
        self.commands.voice.search = None;
        match found {
            Some(voices) => self.go_to_next_voice(&voices),
            None => self.say_command_notice(CommandNotice::Unavailable),
        }
    }

    fn go_to_next_voice(&mut self, voices: &VoiceShelf) -> Result<(), Box<dyn Error>> {
        let language = self.voice.language();
        match next_voice(voices, &self.commands.voice.told, language) {
            None => self.answer_voice(messages::voices::no_other(language)),
            Some(NextVoice::Incomplete(voice, text)) => {
                self.commands.voice.told = voice;
                self.answer_voice(&text)
            }
            Some(NextVoice::Whole(voice)) => {
                self.commands.voice.told = voice;
                if same_voice(&voice, &self.commands.voice.speaking, voices) {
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

#[cfg(test)]
mod test_suite {
    #![allow(clippy::unwrap_used)]

    use std::time::Duration;

    use super::*;

    // A file that takes long to be unpacked does not hold the reader, which can also close.
    #[test]
    fn the_reader_does_not_wait_for_the_folder() {
        let (release, barrier) = sync_channel::<()>(1);
        let search = Search::start(move || {
            let _ = barrier.recv();
            VoiceShelf::default()
        });
        let Search(found) = search.unwrap();
        assert_eq!(found.try_recv().err(), Some(TryRecvError::Empty));
        release.send(()).unwrap();
        let shelf = found.recv_timeout(Duration::from_secs(30)).unwrap();
        assert_eq!(shelf.voices(), []);
    }
}
