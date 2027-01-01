//! One order sequence for the navigation voice and the reading voice, Daniela.
//!
//! Navigation speaks with eSpeak, or with a second and smaller Piper voice.

mod control;
mod orders;
mod portions;
mod reading;

pub use control::ControlMixed;

use std::thread::{self, Thread};

use application_layer::{ChunkSpeech, SpeechEngine, voice_port::HoursSpeech};
use concurrency::MarkGeneration;
use domain::Priority;

use crate::espeak::{blocks_of_speech, hours_speech, take_start_order};
use crate::{ErrorEngineSpeech, ErrorPiperEngine, Espeak, IdPhonemes, Piper};

use super::engine_reader::ErrorConsumerOfSpeech;
use orders::{OrderMixed, QueueMixed, TypeOrder};
use portions::Portions;
use reading::Phonemizer;

const WITHOUT_PCM: ChunkSpeech = ChunkSpeech {
    samples: 0,
    completed_record: false,
};
const END: ChunkSpeech = ChunkSpeech {
    samples: 0,
    completed_record: true,
};
const REMEMBERED_FAST_COMMANDS: usize = 256;

#[derive(Clone, Copy)]
enum Synthesis {
    QuickPath(u64),
    Phonemes(IdPhonemes, TypeOrder),
    Neural(TypeOrder),
}

#[derive(Clone, Copy)]
struct Active {
    id: u64,
    synthesis: Synthesis,
}

/// The two engines with a bounded queue and a single PCM output.
pub struct EngineMixed {
    espeak: Espeak,
    piper: Piper,
    navigation: Option<Piper>,
    control: ControlMixed,
    mark: MarkGeneration,
    pending_queue: QueueMixed,
    phonemizer: Phonemizer,
    portions: Portions,
    active: Option<Active>,
    startup_state: Option<u64>,
    ids_fast: [(u64, u64); REMEMBERED_FAST_COMMANDS],
}

impl EngineMixed {
    pub(super) fn new(espeak: Espeak, piper: Piper, navigation: Option<Piper>) -> Self {
        let control = ControlMixed::new(
            espeak.control(),
            piper.control(),
            navigation.as_ref().map(Piper::control),
        );
        let mark = control.current();
        Self {
            espeak,
            piper,
            navigation,
            control,
            mark,
            pending_queue: QueueMixed::new(),
            phonemizer: Phonemizer::new(),
            portions: Portions::new(),
            active: None,
            startup_state: None,
            ids_fast: [(0, 0); REMEMBERED_FAST_COMMANDS],
        }
    }

    pub(super) fn control(&self) -> ControlMixed {
        self.control.clone()
    }

    pub(super) fn frequency(&self) -> u32 {
        self.espeak.frequency()
    }

    pub(super) fn last_order(&self) -> u64 {
        self.pending_queue.last_id()
    }

    pub(super) fn register_consumer(&self, threadlet: Thread) -> Result<(), ErrorConsumerOfSpeech> {
        self.espeak
            .register_consumer(threadlet.clone())
            .map_err(ErrorConsumerOfSpeech::Espeak)?;
        if let Some(navigation) = &self.navigation {
            navigation
                .register_consumer(threadlet.clone())
                .map_err(ErrorConsumerOfSpeech::Daniela)?;
        }
        self.piper
            .register_consumer(threadlet)
            .map_err(ErrorConsumerOfSpeech::Daniela)
    }

    pub(super) fn without_activity(&self) -> bool {
        self.mark != self.control.current()
            || (self.active.is_none() && !self.pending_queue.has_pending_items())
    }

    pub(super) fn take_start(&mut self) -> Option<u64> {
        self.startup_state
            .take()
            .filter(|_| self.mark == self.control.current())
    }

    pub(super) fn begin_reading(&mut self, text: &str) -> Result<(), ErrorEngineSpeech> {
        self.admit(TypeOrder::Reading, text, Priority::Enqueue)
    }

    pub(super) fn blocks_of_speech(&self) -> (u64, u64) {
        blocks_of_speech(&self.espeak)
    }

    pub(super) fn hours_speech(&self) -> Vec<HoursSpeech> {
        hours_speech(&self.espeak)
            .into_iter()
            .filter_map(|mut hours| {
                let (local, global) = self.ids_fast[index_fast(hours.order)];
                if local != hours.order {
                    return None;
                }
                hours.order = global;
                Some(hours)
            })
            .collect()
    }

    fn admit(
        &mut self,
        value_type: TypeOrder,
        text: &str,
        precedence: Priority,
    ) -> Result<(), ErrorEngineSpeech> {
        self.adopt_cutoff()?;
        self.make_way(text, precedence)?;
        self.pending_queue
            .admit(value_type, text, precedence, self.mark)?;
        Ok(())
    }

    // Do to the phrases before a new one what its priority asks for.
    fn make_way(&mut self, text: &str, precedence: Priority) -> Result<(), ErrorEngineSpeech> {
        let busy = !self.without_activity();
        match precedence {
            Priority::Removal if busy => {
                self.pending_queue.validate_input(text)?;
                Err(ErrorEngineSpeech::Busy)
            }
            Priority::Interrupt if busy => {
                self.pending_queue.validate_admission(text, self.mark)?;
                self.cancel()
            }
            // A phrase that nobody has started to say stays before the notice.
            Priority::Replace => {
                self.pending_queue.validate_admission(text, self.mark)?;
                let waiting = usize::from(self.active.is_none());
                self.pending_queue.keep_first(waiting);
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn adopt_cutoff(&mut self) -> Result<(), ErrorEngineSpeech> {
        let mark = self.control.current();
        if self.mark == mark {
            return Ok(());
        }
        self.mark = mark;
        self.pending_queue.drop_stale(mark);
        self.startup_state = None;
        match self.active.take().map(|active| active.synthesis) {
            Some(Synthesis::QuickPath(_)) => self.espeak.cancel(),
            Some(Synthesis::Neural(target)) => {
                neural_voice(&mut self.piper, &mut self.navigation, target)
                    .cancel()
                    .map_err(|_| ErrorEngineSpeech::Disconnected)
            }
            Some(Synthesis::Phonemes(submission, _)) => {
                self.phonemizer.cancel(&mut self.espeak, submission);
                Ok(())
            }
            None => Ok(()),
        }
    }

    fn dispatch(&mut self, order: &OrderMixed) -> Result<Active, ErrorEngineSpeech> {
        let id = order.id;
        let synthesis = match order.value_type {
            TypeOrder::QuickPath if self.navigation.is_none() => {
                self.espeak
                    .launch(order.text(), Priority::Enqueue)
                    .map_err(|error| match error {
                        ErrorEngineSpeech::QueueFull => {
                            ErrorEngineSpeech::AnnouncementDiscarded { id }
                        }
                        _ => error,
                    })?;
                let local = self.espeak.last_order();
                self.ids_fast[index_fast(local)] = (local, id);
                Synthesis::QuickPath(local)
            }
            target => {
                self.portions.begin(order.text());
                self.read_portion(id, target)?
            }
        };
        Ok(Active { id, synthesis })
    }

    fn move_ahead(
        &mut self,
        active: &mut Active,
        destination: &mut [f32],
    ) -> Result<ChunkSpeech, ErrorEngineSpeech> {
        match active.synthesis {
            Synthesis::QuickPath(local) => self.remove_fast(active.id, local, destination),
            Synthesis::Phonemes(submission, target) => {
                self.hand_over(active, submission, target)?;
                if matches!(active.synthesis, Synthesis::Phonemes(..)) {
                    return Ok(WITHOUT_PCM);
                }
                self.remove_neural(active.id, target, destination)
            }
            Synthesis::Neural(target) => {
                let mut chunk = self.remove_neural(active.id, target, destination)?;
                if chunk.completed_record && self.portions.advance() {
                    chunk.completed_record = false;
                    active.synthesis = self.read_portion(active.id, target)?;
                }
                Ok(chunk)
            }
        }
    }

    fn remove_fast(
        &mut self,
        id: u64,
        local: u64,
        destination: &mut [f32],
    ) -> Result<ChunkSpeech, ErrorEngineSpeech> {
        match self.espeak.synthesize_per_order(destination) {
            Ok(audio_chunk) => {
                self.startup_state = take_start_order(&mut self.espeak)
                    .filter(|startup_state| *startup_state == local)
                    .map(|_| id);
                Ok(audio_chunk)
            }
            Err(
                ErrorEngineSpeech::AnnouncementDiscarded { id: previous }
                | ErrorEngineSpeech::AnnouncementFailed { id: previous, .. },
            ) if previous < local => {
                // The notice of a cut order may stay ahead of the current PCM; ensure another turn
                // even if the worker is already asleep.
                thread::current().unpark();
                Ok(WITHOUT_PCM)
            }
            Err(ErrorEngineSpeech::AnnouncementDiscarded { .. }) => {
                Err(ErrorEngineSpeech::AnnouncementDiscarded { id })
            }
            Err(ErrorEngineSpeech::AnnouncementFailed { source_object, .. }) => {
                Err(ErrorEngineSpeech::AnnouncementFailed { id, source_object })
            }
            Err(error) => Err(error),
        }
    }

    fn remove_neural(
        &mut self,
        id: u64,
        target: TypeOrder,
        destination: &mut [f32],
    ) -> Result<ChunkSpeech, ErrorEngineSpeech> {
        let voice = neural_voice(&mut self.piper, &mut self.navigation, target);
        let audio_chunk = voice
            .synthesize_per_order(destination)
            .map_err(|error| match error {
                ErrorPiperEngine::AnnouncementFailed { source_object, .. } => {
                    ErrorEngineSpeech::AnnouncementPiper { id, source_object }
                }
                _ => ErrorEngineSpeech::Disconnected,
            })?;
        let start = voice.take_start_order();
        self.startup_state = start.filter(|_| self.portions.is_first()).map(|_| id);
        Ok(audio_chunk)
    }
}

impl SpeechEngine for EngineMixed {
    type Error = ErrorEngineSpeech;

    fn launch(&mut self, text: &str, precedence: Priority) -> Result<(), Self::Error> {
        self.admit(TypeOrder::QuickPath, text, precedence)
    }

    fn synthesize(&mut self, destination: &mut [f32]) -> Result<ChunkSpeech, Self::Error> {
        self.adopt_cutoff()?;
        self.startup_state = None;
        if self.active.is_none() {
            let Some(order) = self.pending_queue.following(self.mark) else {
                return Ok(END);
            };
            self.active = Some(self.dispatch(&order)?);
        }
        let Some(mut active) = self.active else {
            return Err(ErrorEngineSpeech::Protocol);
        };
        let audio_chunk = self.move_ahead(&mut active, destination);
        self.active = Some(active);
        if self.mark != self.control.current() {
            self.adopt_cutoff()?;
            return Ok(END);
        }
        match audio_chunk {
            Ok(mut audio_chunk) if audio_chunk.completed_record => {
                self.active = None;
                if self.pending_queue.has_pending_items() {
                    audio_chunk.completed_record = false;
                    thread::current().unpark();
                }
                Ok(audio_chunk)
            }
            Err(error) => {
                self.active = None;
                Err(error)
            }
            outcome => outcome,
        }
    }

    fn cancel(&mut self) -> Result<(), Self::Error> {
        let cutoff = self.control.cut_off().map_err(|error| match error {
            crate::ErrorControlSpeech::ClosedItem => ErrorEngineSpeech::Disconnected,
            crate::ErrorControlSpeech::GenerationExhausted => {
                ErrorEngineSpeech::GenerationExhausted
            }
        });
        cutoff.and(self.adopt_cutoff())
    }
}

/// Reading always uses Daniela; navigation uses its own voice when there is one.
fn neural_voice<'a, V>(
    reading: &'a mut V,
    navigation: &'a mut Option<V>,
    target: TypeOrder,
) -> &'a mut V {
    match (target, navigation) {
        (TypeOrder::QuickPath, Some(navigation)) => navigation,
        _ => reading,
    }
}

fn index_fast(local: u64) -> usize {
    usize::try_from(local % REMEMBERED_FAST_COMMANDS as u64).unwrap_or_default()
}

#[cfg(test)]
mod test_suite {
    use super::{TypeOrder, neural_voice};

    // Each order goes to its own voice, and everything to Daniela when she is the only one.
    #[test]
    fn navigation_has_its_own_voice() {
        for (mut navigation, expected) in [(Some("own"), "own"), (None, "daniela")] {
            let mut reading = "daniela";
            let mut voice = |target| *neural_voice(&mut reading, &mut navigation, target);
            assert_eq!(voice(TypeOrder::QuickPath), expected);
            assert_eq!(voice(TypeOrder::Reading), "daniela");
        }
    }
}
