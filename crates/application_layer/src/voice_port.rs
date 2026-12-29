//! The voice as the loop knows it: it takes phrases, tells what becomes of them, and never waits.

use std::error::Error;
use std::sync::Arc;
use std::time::Instant;

use concurrency::MarkGeneration;
use domain::{ClassAnnouncement, ProgressPercent};

use crate::SpeechRefusal;
use crate::continuous_reading::EndOfWait;
use crate::marks::NoticeFrame;
use crate::spoken_memory::Unheard;

/// The voice, or the output of the sound, does not work any more.
#[derive(Debug, thiserror::Error)]
#[error(transparent)]
pub struct VoiceBroken(Box<dyn Error + Send + Sync>);

impl VoiceBroken {
    /// Keeps the cause for the journal.
    #[must_use]
    pub fn new(cause: impl Into<Box<dyn Error + Send + Sync>>) -> Self {
        Self(cause.into())
    }
}

/// A moment of the voice. It is over once something cuts what sounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VoiceMark(MarkGeneration);

impl VoiceMark {
    /// The moment of this generation of the audio.
    #[must_use]
    pub const fn new(generation: MarkGeneration) -> Self {
        Self(generation)
    }

    /// The generation of the audio at that moment.
    #[must_use]
    pub const fn generation(self) -> MarkGeneration {
        self.0
    }
}

/// What the voice tells about its orders, which it says in the order it received them.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EventOrderSpeech {
    Start(u64),
    Failure(u64),
    /// The voice has nothing else to say, and its last order had no sound.
    Silence(u64),
}

/// A line of a continuous reading that the voice has taken.
#[derive(Clone, Copy, Debug)]
pub struct OrderOfReading {
    id: u64,
    mark: VoiceMark,
}

impl OrderOfReading {
    /// The order with this number, taken at this moment.
    #[must_use]
    pub const fn new(id: u64, mark: VoiceMark) -> Self {
        Self { id, mark }
    }

    /// The moment when it was taken.
    #[must_use]
    pub const fn mark(&self) -> VoiceMark {
        self.mark
    }

    /// Whether an event ends the wait for this order. A later one only sounds first if this one was
    /// left out.
    #[must_use]
    pub fn end_of_wait(&self, event: EventOrderSpeech) -> Option<EndOfWait> {
        match event {
            EventOrderSpeech::Start(id) | EventOrderSpeech::Silence(id) if id > self.id => {
                Some(EndOfWait::LeftOut)
            }
            EventOrderSpeech::Start(id) | EventOrderSpeech::Silence(id) => {
                (id == self.id).then_some(EndOfWait::Finished)
            }
            EventOrderSpeech::Failure(id) => (id == self.id).then_some(EndOfWait::Failed),
        }
    }
}

/// What the voice did with a text of a continuous reading.
pub enum TurnOfReading {
    Taken(OrderOfReading),
    /// There was no room for it. It is offered again while nothing cuts the voice of this mark.
    Refused(VoiceMark),
    /// The voice sleeps or cannot say it.
    Ended,
}

/// What happened in one pass of [`VoiceOutput::move_ahead`].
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
    pub order: Option<EventOrderSpeech>,
}

/// The times of an order.
#[derive(Clone, Copy, Debug)]
pub struct HoursSpeech {
    pub order: u64,
    pub taken: Option<Instant>,
    pub first_pcm: Option<Instant>,
    pub end_point: Option<Instant>,
}

/// A short sound of the reader.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// The arrows go through the page, or go back to the application.
    WebMode { is_navigation: bool },
    /// The next letter is a capital one.
    Capital,
    /// The word that was said is not well written.
    Spelling,
    /// How far a task is.
    Progress(ProgressPercent),
}

/// The voice end to end, from the phrase to the sound.
pub trait VoiceOutput: QuietVoice + VoiceOrders + VoiceState + VoiceReport {
    /// Goes on with what is being said, as far as it can without waiting.
    ///
    /// # Errors
    /// The voice or its sound does not work any more.
    fn move_ahead(&mut self) -> Result<Progress, VoiceBroken>;

    /// Says a phrase in the place of any other.
    ///
    /// # Errors
    /// The voice did not take it.
    fn say(&mut self, phrase: &str) -> Result<(), SpeechRefusal> {
        self.say_echo(phrase, None)
    }

    /// Says a phrase in the place of any other. With a character, it is the echo of that key.
    ///
    /// # Errors
    /// The voice did not take it.
    fn say_echo(&mut self, phrase: &str, character: Option<char>) -> Result<(), SpeechRefusal>;

    /// Says a phrase with the priority of its class.
    ///
    /// # Errors
    /// The voice did not take it.
    fn announce(&mut self, phrase: &str, class: ClassAnnouncement) -> Result<(), SpeechRefusal>;

    /// Says a phrase after what is being said.
    ///
    /// # Errors
    /// The voice did not take it.
    fn keep_going(&mut self, phrase: &str) -> Result<(), SpeechRefusal>;

    /// Says a line of a continuous reading after the others.
    ///
    /// # Errors
    /// The voice did not take it, and it is not for lack of room.
    fn continue_reading(&mut self, phrase: &str) -> Result<TurnOfReading, SpeechRefusal>;

    /// Gives the voice time to prepare a phrase that may come next. Nothing sounds.
    fn anticipate(&mut self, phrase: &str);

    /// Cuts what is being said.
    ///
    /// # Errors
    /// The voice or its sound does not work any more.
    fn cut_off(&mut self) -> Result<(), VoiceBroken>;

    /// Adopts a cut that was made from outside the loop.
    ///
    /// # Errors
    /// The voice or its sound does not work any more.
    fn adopt_cutoff(&mut self) -> Result<(), VoiceBroken>;

    /// Plays a short sound where it does not cover a phrase.
    fn play(&mut self, tone: Tone);
}

/// Leaves the voice silent, for another reader or for an application that speaks by itself.
pub trait QuietVoice {
    /// Discards what is asked to be said, because another reader speaks. It cuts nothing.
    fn mute_audio(&mut self);

    /// Speaks again because the other reader is not there, and tells whether it was silent.
    fn unmute(&mut self) -> bool;

    /// Leaves the voice asleep, or wakes it.
    fn sleep(&mut self, is_asleep: bool);
}

/// What the voice remembers of its orders.
pub trait VoiceOrders {
    /// Tells which cause the next order is for.
    fn assign_cause(&mut self, cause: u32);

    /// Watches for the first sound of the phrases of this notice.
    fn watch_first_sound(&mut self, notice: Arc<NoticeFrame>);

    /// Takes what the voice had left when it was cut.
    fn take_unheard(&mut self) -> Unheard;

    /// Forgets what was cut.
    fn forget_unheard(&mut self);

    /// Tells once that the voice goes on without a setting that it could not take.
    fn take_lost_setting(&mut self) -> bool;

    /// Whether there is a sound now, or right after a key.
    fn expects_sound(&mut self) -> bool;
}

/// What the voice is doing now.
pub trait VoiceState {
    /// Whether a phrase is being said, or part of it has still to be written.
    fn active(&self) -> bool;

    /// Whether something sounds, or the end of a phrase has not come out yet.
    fn sounds(&self) -> bool;

    /// Whether it sleeps because of the application of the focus.
    fn is_asleep(&self) -> bool;

    /// Whether it has nothing to do, so the output of a terminal may go in.
    fn accepts_terminal_output(&self) -> bool;

    /// The number of the last phrase that the voice took.
    fn last_order(&self) -> u64;

    /// The cause of an order, or zero if it is not known.
    fn cause_of_order(&self, order: u64) -> u32;

    /// A mark of the voice as it is now.
    fn mark_of_now(&self) -> Option<VoiceMark>;

    /// Whether nothing has cut the voice since this mark.
    fn voice_uncut(&self, mark: VoiceMark) -> bool;
}

/// What the voice counts of its own work, for the diagnostics.
pub trait VoiceReport {
    /// How many samples are ahead of what sounds.
    fn depth(&self) -> u64;

    /// How many blocks the voice gave, and how many had no sound.
    fn blocks_of_speech(&self) -> (u64, u64);

    /// The times of the orders, for the report.
    fn hours_speech(&self) -> Vec<HoursSpeech>;
}

/// Where the sound goes.
pub trait SoundOutput {
    /// Wakes the output for a sound, or lets it rest after a long silence.
    ///
    /// # Errors
    /// The output does not work any more.
    fn follow(&mut self, sound: bool) -> Result<(), VoiceBroken>;

    /// How the output is.
    ///
    /// # Errors
    /// The output does not work any more.
    fn check_state(&mut self) -> Result<SoundStatus, VoiceBroken>;
}

/// How the output of the sound is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SoundStatus {
    pub connected: bool,
    /// The sound has just gone to a wireless device.
    pub bluetooth: bool,
}
