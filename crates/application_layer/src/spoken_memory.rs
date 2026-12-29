//! What the voice still has to say, to go on after a pause.
//!
//! The engine does not tell which word sounds, so the place is worked out from the time that has
//! passed and from the pace of the phrases before.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Phrases that wait at the same time. The engine takes fewer.
const PHRASES: usize = 8;
/// Characters in a second, before any phrase has been measured. A slow pace repeats a few words.
const FIRST_PACE: f32 = 12.0;
/// A shorter phrase says little about the pace, and is said again from its beginning.
const SHORT: usize = 40;
/// The output may still have the end of a phrase after its last sample was written.
const TAIL: Duration = Duration::from_millis(200);
/// Characters that are repeated, to take the thread again.
const REPEATED: usize = 12;

struct Phrase {
    order: u64,
    text: Box<str>,
    started: Option<Instant>,
    ended: Option<Instant>,
    /// A line of a reading, which the reading can give again.
    is_reading: bool,
}

pub struct SpokenMemory {
    phrases: VecDeque<Phrase>,
    pace: f32,
}

/// What was left to say when the voice stopped.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Unheard {
    /// The rest of the phrase that sounded.
    pub current: String,
    /// The phrases that waited for it, except the lines of a reading.
    pub queued: Vec<Box<str>>,
    /// The lines of a reading that waited.
    pub lines: Vec<Box<str>>,
}

impl Default for SpokenMemory {
    // Nothing said yet.
    fn default() -> Self {
        Self {
            phrases: VecDeque::new(),
            pace: FIRST_PACE,
        }
    }
}

impl SpokenMemory {
    /// Everything was cut: nothing is left to hear.
    pub fn forget(&mut self) {
        self.phrases.clear();
    }

    /// A notice takes the place of the phrases that waited, but the one that sounds goes on.
    pub fn forget_queued(&mut self) {
        self.phrases.retain(|phrase| phrase.started.is_some());
    }

    /// Keep a phrase that goes after the others.
    pub fn add(&mut self, order: u64, text: &str, is_reading: bool) {
        if self.phrases.len() == PHRASES {
            self.phrases.pop_front();
        }
        self.phrases.push_back(Phrase {
            order,
            text: text.into(),
            started: None,
            ended: None,
            is_reading,
        });
    }

    /// An order that failed will not sound.
    pub fn drop_failed(&mut self, order: u64) {
        self.phrases.retain(|phrase| phrase.order != order);
    }

    /// Note that an order sounds, so the ones before have ended.
    pub fn start(&mut self, order: u64, now: Instant) {
        self.end_before(order, now);
        let mut phrases = self.phrases.iter_mut();
        if let Some(phrase) = phrases.find(|phrase| phrase.order == order) {
            phrase.started = Some(now);
        }
    }

    /// Note the end of the orders before this one, and learn the pace of the one that sounded. What
    /// ended a while ago is forgotten.
    pub fn end_before(&mut self, order: u64, now: Instant) {
        let mut pace = self.pace;
        self.phrases.retain_mut(|phrase| {
            if phrase.order >= order {
                return true;
            }
            if phrase.ended.is_none() {
                phrase.ended = Some(now);
                pace = phrase
                    .pace(now)
                    .map_or(pace, |own| f32::midpoint(pace, own));
            }
            phrase.may_sound(now)
        });
        self.pace = pace;
    }

    /// Take what nobody has heard. A phrase that has just been written may still sound.
    pub fn take_unheard(&mut self, now: Instant) -> Unheard {
        let mut unheard = Unheard::default();
        for phrase in std::mem::take(&mut self.phrases) {
            if let Some(started) = phrase.started {
                if phrase.may_sound(now) {
                    let heard = now.duration_since(started).as_secs_f32() * self.pace;
                    join(&mut unheard.current, rest_of(&phrase.text, heard));
                }
            } else if phrase.is_reading {
                unheard.lines.push(phrase.text);
            } else {
                unheard.queued.push(phrase.text);
            }
        }
        unheard
    }
}

impl Phrase {
    // Characters in a second of a phrase that ends now, if it is long enough to tell.
    fn pace(&self, now: Instant) -> Option<f32> {
        let length = self.text.chars().count();
        let lasted = now.duration_since(self.started?);
        (length >= SHORT && !lasted.is_zero()).then(|| characters(length) / lasted.as_secs_f32())
    }

    // Tell whether the output may still have a piece of a phrase that sounded.
    fn may_sound(&self, now: Instant) -> bool {
        self.started.is_some()
            && self
                .ended
                .is_none_or(|ended| now.duration_since(ended) < TAIL)
    }
}

// Put a phrase after another one, as two sentences.
fn join(phrase: &mut String, text: &str) {
    if !phrase.is_empty() {
        let ends = phrase.trim_end().ends_with(['.', '!', '?', ':', ',', ';']);
        phrase.push_str(if ends { " " } else { ". " });
    }
    phrase.push_str(text);
}

// The size of a phrase never gets near the limit of a decimal.
fn characters(length: usize) -> f32 {
    f32::from(u16::try_from(length).unwrap_or(u16::MAX))
}

// Give a phrase from some word before the place that was heard.
fn rest_of(text: &str, heard: f32) -> &str {
    let mut place = None;
    for (count, (byte, character)) in text.char_indices().enumerate() {
        if characters(count + REPEATED) > heard {
            break;
        }
        if character.is_whitespace() {
            place = Some(byte);
        }
    }
    if text.chars().count() < SHORT {
        return text;
    }
    place.map_or(text, |byte| text[byte..].trim_start())
}

#[cfg(test)]
mod test_suite {
    use super::*;

    const SENTENCE: &str = "El perro corre por la plaza mientras la gente mira y toma mate al sol.";

    // The rest starts in a whole word, a bit before the place, and a short phrase starts again.
    #[test]
    fn a_pause_goes_on_from_a_whole_word() {
        assert_eq!(rest_of(SENTENCE, 0.0), SENTENCE);
        assert_eq!(rest_of(SENTENCE, 5.0), SENTENCE);
        assert_eq!(
            rest_of(SENTENCE, 40.0),
            "mientras la gente mira y toma mate al sol."
        );
        assert_eq!(rest_of("Guardar, botón", 10.0), "Guardar, botón");
        assert_eq!(rest_of(SENTENCE, 900.0), "sol.");
    }

    // What ended a while ago is not said again, and what waited comes after the phrase that sounded.
    #[test]
    fn only_what_was_not_heard_is_kept() {
        let now = Instant::now();
        let mut memory = SpokenMemory::default();
        memory.add(1, "Primera", false);
        memory.add(2, SENTENCE, true);
        memory.add(3, "Aviso", false);
        memory.add(4, "Tercera", true);
        memory.start(1, now);
        memory.start(2, now + TAIL);
        memory.end_before(2, now + TAIL * 2);
        let unheard = memory.take_unheard(now + TAIL * 2);
        assert_eq!(unheard.current, SENTENCE);
        assert_eq!(unheard.queued, [Box::from("Aviso")]);
        assert_eq!(unheard.lines, [Box::from("Tercera")]);
        assert_eq!(memory.take_unheard(now), Unheard::default());
    }

    // The end of a phrase is still in the output when the next one starts.
    #[test]
    fn the_last_words_are_not_lost() {
        let now = Instant::now();
        let mut memory = SpokenMemory::default();
        memory.add(1, "Guardar", false);
        memory.start(1, now);
        memory.end_before(2, now + TAIL / 2);
        assert_eq!(memory.take_unheard(now + TAIL).current, "Guardar");
        memory.add(2, "Una", true);
        memory.start(2, now);
        memory.add(3, "Dos", true);
        memory.start(3, now + TAIL / 2);
        assert_eq!(memory.take_unheard(now + TAIL).current, "Una. Dos");
        memory.add(4, "Fin", false);
        memory.start(4, now);
        memory.end_before(5, now);
        assert_eq!(memory.take_unheard(now + TAIL), Unheard::default());
    }

    // The voice could not say it, so nobody waits for it.
    #[test]
    fn an_order_that_failed_is_not_kept() {
        let now = Instant::now();
        let mut memory = SpokenMemory::default();
        memory.add(1, "Falla", false);
        memory.add(2, "Sigue", false);
        memory.drop_failed(1);
        assert_eq!(memory.take_unheard(now).queued, [Box::from("Sigue")]);
    }

    // The phrase that sounds is still known after a notice took the place of the next one.
    #[test]
    fn a_notice_does_not_hide_the_phrase_that_sounds() {
        let now = Instant::now();
        let mut memory = SpokenMemory::default();
        memory.add(1, SENTENCE, true);
        memory.add(2, "Segunda", true);
        memory.start(1, now);
        memory.forget_queued();
        memory.add(3, "Ventana nueva", false);
        let unheard = memory.take_unheard(now);
        assert_eq!(unheard.current, SENTENCE);
        assert_eq!(unheard.queued, [Box::from("Ventana nueva")]);
    }

    // A phrase that was measured makes the next place better.
    #[test]
    fn the_pace_is_learnt() {
        let now = Instant::now();
        let mut memory = SpokenMemory::default();
        memory.add(1, SENTENCE, false);
        memory.start(1, now);
        memory.end_before(2, now + Duration::from_secs(2));
        assert!(memory.pace > 20.0);
    }
}
