//! The voice end to end: espeak, the audio ring and the cut, in a single thread.
//!
//! espeak works on its own thread and delivers the PCM through a ring; this side only takes it out
//! in bounded chunks and writes it into the audio ring. No method waits: if there is nothing to do
//! it returns that there was no progress, and the caller decides how long to sleep.

mod causes;
mod order;

use std::error::Error;
use std::sync::Arc;

use application_layer::SpeechEngine;
use domain::{ClassAnnouncement, Priority};
use infrastructure_audio::{
    BenchmarkSounds, ControlAudio, ErrorStreamAudio, MarkAudio, ProducerAudio,
};
use infrastructure_speech::{ControlOfSpeech, EngineReader, ErrorEngineSpeech, HoursSpeech};

pub(super) use self::order::{EndOfWait, EventOrderSpeech, OrderOfReading, TurnOfReading};
use super::assembly::BLOCK_AUDIO;
use super::frame_state::NoticeFrame;
use causes::OrderCauses;

mod announcements;
mod memory;
mod ring;
mod tone;
pub(super) use announcements::{announce, anticipate};
pub(super) use memory::Unheard;

/// Samples taken from espeak in each chunk.
const SAMPLES_PER_CHUNK: usize = 512;

/// What happened in one pass of [`SalidaVoz::avanzar`].
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Progress {
    /// The audio ring accepted samples in this pass.
    pub wrote_value: bool,
    /// Something was done: PCM was taken out or written. Without progress the loop sleeps until the
    /// voice, the audio or the bus wakes it.
    pub advanced: bool,
    /// There were samples to write and the audio ring accepted none: there is no room (the ring is
    /// full or there is already as much current audio ahead of the callback as the lead allows).
    pub blocked_item: bool,
    /// Start of the order's PCM in the audio ring, or a recoverable failure of its synthesis.
    pub(super) order: Option<EventOrderSpeech>,
}

// Keep application sleep independent of keyboard ownership.
#[derive(Default)]
pub(super) struct Silence {
    other_reader: bool,
    pub(super) sleeping: bool,
}

impl Silence {
    // Both restrictions must clear before speaking.
    fn active(&self) -> bool {
        self.other_reader || self.sleeping
    }
}

/// The voice and the audio output, with the chunk being passed from one to the other.
pub struct SpeechOutput {
    language: messages::language::SessionLanguage,
    engine: EngineReader,
    control_speech: ControlOfSpeech,
    control_audio: ControlAudio,
    producer: ProducerAudio<BLOCK_AUDIO>,
    audio_chunk: [f32; SAMPLES_PER_CHUNK],
    /// First sample of the chunk the audio ring has not yet accepted.
    desde: usize,
    /// End of the valid samples of the chunk.
    hasta: usize,
    /// Starts being valid when the output ring accepts the chunk's PCM.
    start_pending: Option<u64>,
    /// The last order that sounded, failed or ended in silence.
    last_started: u64,
    /// The last order that waits its turn and that nobody would say again.
    last_unrepeated: u64,
    /// An order that failed, until another one sounds or nothing is left to say.
    failed: Option<u64>,
    /// espeak has already delivered the phrase's last chunk.
    completed_record: bool,
    active: bool,
    // The voice was cut, so the answer that replaces it comes next.
    replaced: bool,
    /// Another reader has the keyboard: the voice queues nothing (f08.002).
    pub(super) silence: Silence,
    /// Which cause each order has, and who waits for its first sound.
    causes: OrderCauses,
    /// Tones generated when mounting the voice, at the engine's frequency.
    sounds: BenchmarkSounds,
    /// The spelling tone that awaits the end of the current voice.
    tone: Option<tone::PendingTone>,
    memory: memory::SpokenMemory,
}

impl SpeechOutput {
    #[must_use]
    pub fn new_instance(
        engine: EngineReader,
        control_audio: ControlAudio,
        producer: ProducerAudio<BLOCK_AUDIO>,
        language: messages::language::SessionLanguage,
        sounds: BenchmarkSounds,
    ) -> Self {
        let control_speech = engine.control();
        Self {
            language,
            engine,
            control_speech,
            control_audio,
            producer,
            audio_chunk: [0.0; SAMPLES_PER_CHUNK],
            desde: 0,
            hasta: 0,
            start_pending: None,
            last_started: 0,
            last_unrepeated: 0,
            failed: None,
            completed_record: false,
            active: false,
            replaced: false,
            silence: Silence::default(),
            causes: OrderCauses::default(),
            sounds,
            tone: None,
            memory: memory::SpokenMemory::new_item(),
        }
    }

    // A phrase that is cut will not sound, so its notice cannot take the sound of the next one.
    pub(super) fn watch_first_sound(&mut self, notice: Arc<NoticeFrame>) {
        self.causes.watch(notice);
    }

    pub(super) const fn language(&self) -> messages::language::SessionLanguage {
        self.language
    }

    /// States which cause the next order sent to the voice is for, so that its hours in the espeak
    /// worker are attributed to it. Only one order's worth.
    pub(crate) fn assign_cause(&mut self, cause: u32) {
        self.causes.next = cause;
    }

    /// Leaves the voice silent: what is asked to be said is discarded without reaching the engine.
    /// What was already said is not cut. Used when another reader has the keyboard and is already
    /// speaking (f08.002).
    pub(crate) fn mute_audio(&mut self) {
        self.silence.other_reader = true;
    }

    /// Speaks again because the other reader is no longer there, and says whether it was silent
    /// (f08.002).
    pub(crate) fn unmute(&mut self) -> bool {
        std::mem::take(&mut self.silence.other_reader)
    }

    /// The cause of an engine order, if it was attributed and is still remembered; zero if not.
    #[must_use]
    pub(crate) fn cause_of_order(&self, order: u64) -> u32 {
        self.causes.of_order(order)
    }

    /// Records the cause of the order the engine just accepted and considers it spent.
    fn note_cause_of_order(&mut self) {
        self.causes.note(self.engine.last_order());
    }

    /// There is a phrase in progress: it is being synthesized or there is audio left to write.
    #[must_use]
    pub const fn active(&self) -> bool {
        self.active
    }

    // Say whether the output has a sound now or right after a key. A tone needs it awake too.
    pub(super) fn expects_sound(&mut self) -> bool {
        std::mem::take(&mut self.replaced) || self.active || self.tone.is_some()
    }

    pub(super) fn accepts_terminal_output(&self) -> bool {
        !self.active && self.engine.without_activity()
    }

    /// `true` if advancing is needed: the voice active or the engine with pending work. An order
    /// may stay queued even when the previous one has ended; in that case the voice is active again
    /// and the PCM does not wait idle.
    fn reactivate(&mut self) -> bool {
        if self.active {
            return true;
        }
        if self.engine.without_activity() {
            return false;
        }
        self.completed_record = false;
        self.active = true;
        true
    }

    /// The current samples written ahead of the callback in the last block.
    #[must_use]
    pub fn depth(&self) -> u64 {
        self.control_audio.depth()
    }

    /// Blocks published by the worker and how many are entirely zero.
    #[must_use]
    pub fn blocks_of_speech(&self) -> (u64, u64) {
        infrastructure_speech::engine_reader::blocks_of_speech(&self.engine)
    }

    /// The worker's times in order (taken, first PCM and end), for the report.
    #[must_use]
    pub fn hours_speech(&self) -> Vec<HoursSpeech> {
        infrastructure_speech::engine_reader::hours_speech(&self.engine)
    }

    /// Cuts whatever is being said: invalidates the audio already written and the pending
    /// synthesis, and discards the chunk that was waiting for room. It does not call C nor wait.
    ///
    /// # Errors
    /// The audio or voice generations are exhausted, or the voice was closed.
    pub fn cut_off(&mut self) -> Result<(), Box<dyn Error>> {
        self.control_audio.cut_off()?;
        self.control_speech.cut_off()?;
        self.memory.forget();
        self.adopt_cutoff()
    }

    /// Sends the phrase to the engine, interrupting any other.
    ///
    /// # Errors
    /// The engine rejected the text or is closed.
    pub fn say(&mut self, phrase: &str) -> Result<(), ErrorEngineSpeech> {
        self.say_echo(phrase, None)
    }

    pub(super) fn say_echo(
        &mut self,
        phrase: &str,
        character: Option<char>,
    ) -> Result<(), ErrorEngineSpeech> {
        if self.silence.active() {
            return Ok(());
        }
        self.causes.keep_first_sound(self.causes.next);
        let clip = character
            .filter(|_| {
                self.language == messages::language::SessionLanguage::Spanish
                    && matches!(self.engine, EngineReader::Daniela(_))
            })
            .and_then(messages::key_clip_character);
        if let Some(clip) = clip {
            infrastructure_speech::engine_reader::start_echo(&mut self.engine, phrase, clip)?;
        } else {
            self.engine.launch(phrase, Priority::Interrupt)?;
        }
        self.note_cause_of_order();
        self.memory.forget();
        self.memory.add(self.engine.last_order(), phrase, false);
        self.complete();
        self.active = true;
        Ok(())
    }

    /// Adopts a cut made from outside the loop (the input thread): discards the pending chunk and
    /// binds the producer to the current audio generation, without raising it again.
    ///
    /// # Errors
    /// The audio flow ran out or preparation failed for a cause other than a cut race.
    pub fn adopt_cutoff(&mut self) -> Result<(), Box<dyn Error>> {
        self.complete();
        self.causes.keep_first_sound(0);
        self.replaced = true;
        let Some(mark) = self.control_audio.current_item() else {
            return Ok(());
        };
        match self.producer.prepare_generation(&mark) {
            Ok(()) | Err(ErrorStreamAudio::GenerationObsolete) => Ok(()),
            Err(error) => Err(error.into()),
        }
    }

    /// Adds text at the end of what is being said, without cutting it: it is the second time of a
    /// focus. If the previous phrase has already ended, this one starts alone.
    ///
    /// # Errors
    /// The engine rejected the text or is closed.
    pub fn keep_going(&mut self, phrase: &str) -> Result<(), ErrorEngineSpeech> {
        self.enqueue(phrase, ClassAnnouncement::ContinuationFocus)
            .map(|_| ())
    }

    /// Queues a line and returns the identity that can enable the next one.
    pub(super) fn continue_reading(
        &mut self,
        phrase: &str,
    ) -> Result<TurnOfReading, ErrorEngineSpeech> {
        let Some(mark) = self.control_audio.current_item() else {
            self.causes.next = 0;
            return Ok(TurnOfReading::Ended);
        };
        match self.enqueue(phrase, ClassAnnouncement::SayAll) {
            Ok(Some(id)) => Ok(TurnOfReading::Taken(OrderOfReading { id, mark })),
            Ok(None) => Ok(TurnOfReading::Ended),
            Err(ErrorEngineSpeech::QueueFull) => Ok(TurnOfReading::Refused(mark)),
            Err(error) => Err(error),
        }
    }

    pub(super) fn reading_current(&self, order: &OrderOfReading) -> bool {
        self.voice_uncut(&order.mark)
    }

    /// A mark of the voice as it is now.
    pub(super) fn mark_of_now(&self) -> Option<MarkAudio> {
        self.control_audio.current_item()
    }

    /// Whether nothing has cut the voice since this mark.
    pub(super) fn voice_uncut(&self, mark: &MarkAudio) -> bool {
        self.control_audio.is_up_to_date(mark)
    }

    fn enqueue(
        &mut self,
        phrase: &str,
        class_kind: ClassAnnouncement,
    ) -> Result<Option<u64>, ErrorEngineSpeech> {
        if self.silence.active() {
            return Ok(None);
        }
        announce(self, phrase, class_kind)?;
        self.completed_record = false;
        self.active = true;
        Ok(Some(self.engine.last_order()))
    }

    /// One pass: takes a chunk from espeak if none is pending and writes what the audio ring
    /// accepts. An announcement that espeak discards or fails ends without cutting the loop.
    ///
    /// # Errors
    /// The voice engine died or the audio flow stopped accepting samples.
    pub fn move_ahead(&mut self) -> Result<Progress, Box<dyn Error>> {
        if let Some(progress) = self.tone_at_boundary()? {
            return Ok(progress);
        }
        if !self.reactivate() {
            return Ok(self.end_after_failure());
        }
        let mut advance = Progress::default();
        if self.desde == self.hasta && !self.completed_record {
            advance = self.remove_chunk()?;
        }
        if let Some(progress) = self.tone_before_order(advance)? {
            return Ok(progress);
        }
        self.write_turn(advance)
    }

    /// Requests PCM from the engine and keeps the start associated with the chunk until it is
    /// written.
    fn remove_chunk(&mut self) -> Result<Progress, Box<dyn Error>> {
        let audio_chunk = match self.engine.synthesize_per_order(&mut self.audio_chunk) {
            Ok(audio_chunk) => audio_chunk,
            Err(
                ErrorEngineSpeech::AnnouncementDiscarded { id }
                | ErrorEngineSpeech::AnnouncementFailed { id, .. }
                | ErrorEngineSpeech::AnnouncementPiper { id, .. }
                | ErrorEngineSpeech::AnnouncementRhvoice { id, .. }
                | ErrorEngineSpeech::AnnouncementIpa { id, .. },
            ) => {
                self.complete();
                self.last_started = self.last_started.max(id);
                self.failed = Some(id);
                self.memory.drop_failed(id);
                self.causes.drop_failed(id);
                return Ok(Progress {
                    advanced: true,
                    order: Some(EventOrderSpeech::Failure(id)),
                    ..Progress::default()
                });
            }
            Err(error) => return Err(error.into()),
        };
        self.desde = 0;
        self.hasta = audio_chunk.samples.min(SAMPLES_PER_CHUNK);
        self.completed_record = audio_chunk.completed_record;
        self.start_pending =
            infrastructure_speech::engine_reader::take_start_order(&mut self.engine);
        Ok(Progress {
            advanced: self.hasta > 0 || self.completed_record,
            ..Progress::default()
        })
    }
}
