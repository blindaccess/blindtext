//! Changes to the next voice with a key. The reader starts again with it, and the voice says its
//! own name.
//!
//! The folder is read on another thread, and the choice is saved there too: a voice that has just been
//! downloaded may take seconds to be unpacked, and another program may hold the preferences. The keys
//! and the rest of the speech do not wait for it.

use std::error::Error;
use std::fmt::Write as _;
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::thread;

use domain::{PreferenceValue, ReaderVoice, VoiceValue};
use infrastructure_speech::voice_folder::VoiceShelf;
use messages::command_notice::CommandNotice;

use super::ReaderLoop;
use crate::voices::{NextVoice, as_heard, is_whole, next_voice, same_voice, shelf};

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
    /// The voice that was chosen and did not load, so eSpeak speaks. The next key tries it again.
    missing: Option<ReaderVoice>,
    work: Option<Work>,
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

/// What another thread is doing for the key.
enum Work {
    Looking(Receiver<VoiceShelf>),
    /// Whether the preference was written.
    Saving(Receiver<bool>),
}

/// What has come from the other thread.
enum Done {
    Found(VoiceShelf),
    Saved(bool),
}

impl Work {
    // Tell what is done, or that nothing will come. Nothing while it is still going on.
    fn take(&self) -> Option<Result<Done, TryRecvError>> {
        let done = match self {
            Self::Looking(found) => found.try_recv().map(Done::Found),
            Self::Saving(saved) => saved.try_recv().map(Done::Saved),
        };
        Some(done).filter(|done| !matches!(done, Err(TryRecvError::Empty)))
    }
}

// Work on another thread, which wakes this one when it ends.
fn apart<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<Receiver<T>> {
    let (sender, receiver) = sync_channel(1);
    let reader = thread::current();
    let work = move || {
        let _ = sender.send(work());
        reader.unpark();
    };
    let spawned = thread::Builder::new()
        .name("blindtext-voices".into())
        .spawn(work);
    spawned.ok().map(|_| receiver)
}

impl ReaderLoop {
    /// Keeps the voice of a diagnostic for all of it.
    pub(in crate::screen_reader) const fn with_fixed_voice(mut self, is_fixed: bool) -> Self {
        self.commands.voice.is_fixed = is_fixed;
        self
    }

    /// Notes that eSpeak speaks in the place of the voice that was chosen.
    pub(in crate::screen_reader) fn with_missing_voice(mut self, is_missing: bool) -> Self {
        if is_missing {
            let voice = &mut self.commands.voice;
            voice.missing = Some(voice.speaking);
            (voice.speaking, voice.told) = (ReaderVoice::Espeak, ReaderVoice::Espeak);
        }
        self
    }

    /// Looks for the voices again, so that one that has just been downloaded is there.
    pub(super) fn choose_next_voice(&mut self) -> Result<(), Box<dyn Error>> {
        let language = self.voice.language();
        if self.commands.voice.is_fixed {
            return self.answer_voice(messages::voices::not_in_a_diagnostic(language));
        }
        if self.commands.voice.work.is_some() {
            return self.answer_voice(messages::voices::still_looking(language));
        }
        self.go_on_with(apart(shelf).map(Work::Looking))
    }

    // Wait for the other thread, or say that there is none.
    fn go_on_with(&mut self, work: Option<Work>) -> Result<(), Box<dyn Error>> {
        self.commands.voice.work = work;
        if self.commands.voice.work.is_none() {
            return self.say_command_notice(CommandNotice::Unavailable);
        }
        Ok(())
    }

    /// Goes to the next voice once the folder has been read, and starts again once it is saved.
    pub(in super::super) fn advance_voice_choice(&mut self) -> Result<(), Box<dyn Error>> {
        let Some(done) = self.commands.voice.work.as_ref().and_then(Work::take) else {
            return Ok(());
        };
        self.commands.voice.work = None;
        match done {
            Ok(Done::Found(voices)) => self.go_to_next_voice(&voices),
            Ok(Done::Saved(true)) => {
                self.commands.voice.saved = true;
                Ok(())
            }
            Ok(Done::Saved(false)) => {
                self.answer_voice(messages::voices::not_saved(self.voice.language()))
            }
            Err(_) => self.say_command_notice(CommandNotice::Unavailable),
        }
    }

    fn go_to_next_voice(&mut self, voices: &VoiceShelf) -> Result<(), Box<dyn Error>> {
        let language = self.voice.language();
        let missing = self.commands.voice.missing.take();
        if let Some(chosen) = missing.filter(|chosen| is_whole(chosen, voices)) {
            self.commands.voice.told = chosen;
            return self.go_on_with(apart(move || save(chosen)).map(Work::Saving));
        }
        match next_voice(voices, &self.commands.voice.told, language) {
            None => self.answer_voice(messages::voices::no_other(language)),
            Some(NextVoice::Incomplete(voice, text)) => {
                self.commands.voice.told = voice;
                self.answer_voice(&text)
            }
            Some(NextVoice::Whole(voice)) => {
                self.commands.voice.told = voice;
                if same_voice(&voice, &self.commands.voice.speaking, voices) {
                    let heard = as_heard(voice, voices);
                    return self.answer_voice(&messages::voices::chosen(&heard, language));
                }
                self.go_on_with(apart(move || save(voice)).map(Work::Saving))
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

    // Neither a file that takes long to be unpacked nor another program with the preferences holds the
    // reader, which can also close.
    #[test]
    fn the_reader_does_not_wait_for_the_other_thread() {
        const PATIENCE: Duration = Duration::from_secs(20);
        let (release, barrier) = sync_channel::<()>(1);
        // without another thread the barrier ends by itself, and the work would already be done
        let saving = apart(move || barrier.recv_timeout(PATIENCE).is_ok()).unwrap();
        let work = Work::Saving(saving);
        assert!(work.take().is_none());
        release.send(()).unwrap();
        let limit = std::time::Instant::now() + PATIENCE;
        let done = loop {
            if let Some(done) = work.take() {
                break done;
            }
            assert!(std::time::Instant::now() < limit);
            thread::park_timeout(Duration::from_millis(50));
        };
        assert!(matches!(done, Ok(Done::Saved(true))));
        // a thread that dies is an end too
        let work = Work::Looking(apart(|| panic!("a thread that dies")).unwrap());
        while work.take().is_none() {
            assert!(std::time::Instant::now() < limit);
            thread::park_timeout(Duration::from_millis(50));
        }
        assert!(matches!(work.take(), Some(Err(TryRecvError::Disconnected))));
    }
}
