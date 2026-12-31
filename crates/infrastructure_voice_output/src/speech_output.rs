//! The voice end to end: espeak, the audio ring and the cut, in a single thread.
//!
//! espeak works on its own thread and delivers the PCM through a ring; this side only takes it out
//! in bounded chunks and writes it into the audio ring. No method waits: if there is nothing to do
//! it returns that there was no progress, and the caller decides how long to sleep.

mod causes;

use application_layer::{
    SpeechEngine, SpeechRefusal,
    spoken_memory::SpokenMemory,
    voice_port::{
        EventOrderSpeech, OrderOfReading, Progress, Tone, TurnOfReading, VoiceBroken, VoiceOutput,
        VoiceState,
    },
};
use domain::{ClassAnnouncement, KeyClipCharacter, Priority};
use infrastructure_audio::{BenchmarkSounds, ControlAudio, ErrorStreamAudio, ProducerAudio};
use infrastructure_speech::{ControlOfSpeech, EngineReader, engine_reader};

use causes::OrderCauses;
use unrepeated::Unrepeated;

mod announcements;
mod orders;
mod report;
mod ring;
mod state;
mod tone;
mod unrepeated;

/// The recording of a key, if there is one in the language of the reader.
pub type ClipOfKey = fn(char) -> Option<KeyClipCharacter>;

/// Samples of each block of the audio ring.
pub const BLOCK_AUDIO: usize = 64;
/// Samples taken from espeak in each chunk.
const SAMPLES_PER_CHUNK: usize = 512;

// Keep application sleep independent of keyboard ownership.
#[derive(Default)]
struct Silence {
    other_reader: bool,
    sleeping: bool,
}

impl Silence {
    // Both restrictions must clear before speaking.
    fn active(&self) -> bool {
        self.other_reader || self.sleeping
    }
}

/// What the loop has not been told yet.
#[derive(Default)]
struct Owed {
    /// The end of an order without sound that came together with the start of another one.
    silence: Option<EventOrderSpeech>,
    /// The engine did not take a setting, such as the speed, and goes on without it.
    setting: bool,
}

/// The voice and the audio output, with the chunk being passed from one to the other.
pub struct SpeechOutput {
    clip_of: ClipOfKey,
    engine: EngineReader,
    control_speech: ControlOfSpeech,
    control_audio: ControlAudio,
    producer: ProducerAudio<BLOCK_AUDIO>,
    audio_chunk: [f32; SAMPLES_PER_CHUNK],
    /// First sample of the chunk the audio ring has not yet accepted.
    from: usize,
    /// End of the valid samples of the chunk.
    until: usize,
    /// Starts being valid when the output ring accepts the chunk's PCM.
    start_pending: Option<u64>,
    /// The last order that sounded, failed or ended in silence.
    last_started: u64,
    unrepeated: Unrepeated,
    /// An order that failed, until another one sounds or nothing is left to say.
    failed: Option<u64>,
    owed: Owed,
    /// espeak has already delivered the phrase's last chunk.
    completed_record: bool,
    active: bool,
    // The voice was cut, so the answer that replaces it comes next.
    replaced: bool,
    /// Another reader has the keyboard: the voice queues nothing (f08.002).
    silence: Silence,
    /// Which cause each order has, and who waits for its first sound.
    causes: OrderCauses,
    /// Tones generated when mounting the voice, at the engine's frequency.
    sounds: BenchmarkSounds,
    /// The spelling tone that awaits the end of the current voice.
    tone: Option<tone::PendingTone>,
    memory: SpokenMemory,
}

impl SpeechOutput {
    #[must_use]
    pub fn new(
        engine: EngineReader,
        control_audio: ControlAudio,
        producer: ProducerAudio<BLOCK_AUDIO>,
        sounds: BenchmarkSounds,
        clip_of: ClipOfKey,
    ) -> Self {
        let control_speech = engine.control();
        Self {
            clip_of,
            engine,
            control_speech,
            control_audio,
            producer,
            audio_chunk: [0.0; SAMPLES_PER_CHUNK],
            from: 0,
            until: 0,
            start_pending: None,
            last_started: 0,
            unrepeated: Unrepeated::default(),
            failed: None,
            owed: Owed::default(),
            completed_record: false,
            active: false,
            replaced: false,
            silence: Silence::default(),
            causes: OrderCauses::default(),
            sounds,
            tone: None,
            memory: SpokenMemory::default(),
        }
    }

    // Records the cause of the order the engine just accepted and considers it spent.
    fn note_cause_of_order(&mut self) {
        self.causes.note(self.engine.last_order());
    }

    // `true` if advancing is needed: the voice active or the engine with pending work. An order
    // may stay queued even when the previous one has ended; in that case the voice is active again
    // and the PCM does not wait idle.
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

    // Queues a phrase, and gives its number if the voice was awake.
    fn enqueue(
        &mut self,
        phrase: &str,
        class_kind: ClassAnnouncement,
    ) -> Result<Option<u64>, SpeechRefusal> {
        if self.silence.active() {
            return Ok(None);
        }
        self.announce(phrase, class_kind)?;
        self.completed_record = false;
        self.active = true;
        Ok(Some(self.engine.last_order()))
    }
}

impl VoiceOutput for SpeechOutput {
    fn move_ahead(&mut self) -> Result<Progress, VoiceBroken> {
        self.advance()
    }

    fn say_echo(&mut self, phrase: &str, character: Option<char>) -> Result<(), SpeechRefusal> {
        if self.silence.active() {
            return Ok(());
        }
        self.causes.keep_first_sound(self.causes.next);
        let clip = character
            .filter(|_| matches!(self.engine, EngineReader::Daniela(_)))
            .and_then(self.clip_of);
        if let Some(clip) = clip {
            engine_reader::start_echo(&mut self.engine, phrase, clip)?;
        } else {
            self.engine.launch(phrase, Priority::Interrupt)?;
        }
        self.note_cause_of_order();
        self.memory.forget();
        self.memory.add(self.engine.last_order(), phrase, false);
        self.unrepeated.forget();
        self.complete();
        self.active = true;
        Ok(())
    }

    fn announce(
        &mut self,
        phrase: &str,
        class_kind: ClassAnnouncement,
    ) -> Result<(), SpeechRefusal> {
        self.launch_announcement(phrase, class_kind)
    }

    fn keep_going(&mut self, phrase: &str) -> Result<(), SpeechRefusal> {
        self.enqueue(phrase, ClassAnnouncement::ContinuationFocus)
            .map(|_| ())
    }

    fn continue_reading(&mut self, phrase: &str) -> Result<TurnOfReading, SpeechRefusal> {
        let Some(mark) = self.mark_of_now() else {
            self.causes.next = 0;
            return Ok(TurnOfReading::Ended);
        };
        match self.enqueue(phrase, ClassAnnouncement::SayAll) {
            Ok(Some(id)) => Ok(TurnOfReading::Taken(OrderOfReading::new(id, mark))),
            Ok(None) => Ok(TurnOfReading::Ended),
            Err(SpeechRefusal::NoRoom) => Ok(TurnOfReading::Refused(mark)),
            Err(error) => Err(error),
        }
    }

    fn anticipate(&mut self, phrase: &str) {
        if !self.silence.active() {
            engine_reader::anticipate(&mut self.engine, phrase);
        }
    }

    // It invalidates the audio already written and the pending synthesis, and discards the chunk
    // that was waiting for room. It does not call C nor wait.
    fn cut_off(&mut self) -> Result<(), VoiceBroken> {
        self.control_audio.cut_off().map_err(VoiceBroken::new)?;
        self.control_speech.cut_off().map_err(VoiceBroken::new)?;
        self.memory.forget();
        self.adopt_cutoff()
    }

    // The producer is bound to the current generation of the audio, without raising it again.
    fn adopt_cutoff(&mut self) -> Result<(), VoiceBroken> {
        self.complete();
        self.causes.keep_first_sound(0);
        self.unrepeated.forget();
        self.replaced = true;
        let Some(mark) = self.control_audio.current_item() else {
            return Ok(());
        };
        match self.producer.prepare_generation(&mark) {
            Ok(()) | Err(ErrorStreamAudio::GenerationObsolete) => Ok(()),
            Err(error) => Err(VoiceBroken::new(error)),
        }
    }

    fn play(&mut self, tone: Tone) {
        self.arm(tone);
    }
}
