//! Brief PCM of a single voice. The worker invalidates the cache when adjusting or recovering the
//! engine.

use std::sync::atomic::Ordering;

use domain::SpellingMode;

use super::{Espeak, ModeSynthesis, OrderText};

const ENTRIES: usize = 16;
const TEXT_MAXIMUM: usize = 96;
const SAMPLES_MAXIMUM: usize = 32_768;

struct Input {
    operation_mode: ModeSynthesis,
    spoken_text: [u8; TEXT_MAXIMUM],
    sequence_length: usize,
    samples: Vec<i16>,
}

pub(super) struct CacheEspeak {
    entries: Box<[Input]>,
    following: usize,
    capture: Capture,
}

pub(super) struct Capture {
    samples: Vec<i16>,
    over_threshold: bool,
}

impl Capture {
    pub(super) fn add_to_end(&mut self, samples: &[i16]) {
        if self.over_threshold || samples.len() > SAMPLES_MAXIMUM - self.samples.len() {
            self.over_threshold = true;
            return;
        }
        self.samples.extend_from_slice(samples);
    }
}

impl CacheEspeak {
    pub(super) fn new_instance() -> Option<Self> {
        let mut entries = Vec::new();
        entries.try_reserve_exact(ENTRIES).ok()?;
        for _ in 0..ENTRIES {
            entries.push(Input {
                operation_mode: ModeSynthesis::TextContent,
                spoken_text: [0; TEXT_MAXIMUM],
                sequence_length: 0,
                samples: reserve_samples()?,
            });
        }
        Some(Self {
            entries: entries.into_boxed_slice(),
            following: 0,
            capture: Capture {
                samples: reserve_samples()?,
                over_threshold: false,
            },
        })
    }

    pub(super) fn look_up(&self, order: &OrderText) -> Option<&[i16]> {
        let spoken_text = eligible(order)?;
        self.entries
            .iter()
            .find(|input_entry| {
                input_entry.operation_mode == order.operation_mode
                    && input_entry.sequence_length == spoken_text.len()
                    && &input_entry.spoken_text[..input_entry.sequence_length] == spoken_text
            })
            .map(|input_entry| input_entry.samples.as_slice())
    }

    pub(super) fn begin_operation(&mut self, order: &OrderText) -> Option<&mut Capture> {
        eligible(order)?;
        self.capture.over_threshold = false;
        self.capture.samples.clear();
        Some(&mut self.capture)
    }

    pub(super) fn store_value(&mut self, order: &OrderText) {
        let Some(spoken_text) = eligible(order) else {
            return;
        };
        if self.capture.over_threshold
            || self
                .capture
                .samples
                .iter()
                .all(|&demonstration| demonstration == 0)
        {
            return;
        }
        let input_entry = &mut self.entries[self.following];
        input_entry.operation_mode = order.operation_mode;
        input_entry.spoken_text[..spoken_text.len()].copy_from_slice(spoken_text);
        input_entry.sequence_length = spoken_text.len();
        std::mem::swap(&mut input_entry.samples, &mut self.capture.samples);
        self.following = (self.following + 1) % ENTRIES;
    }

    pub(super) fn invalidate(&mut self) {
        for input_entry in &mut self.entries {
            input_entry.sequence_length = 0;
        }
        self.following = 0;
    }
}

fn reserve_samples() -> Option<Vec<i16>> {
    let mut samples = Vec::new();
    samples.try_reserve_exact(SAMPLES_MAXIMUM).ok()?;
    samples.resize(SAMPLES_MAXIMUM, 0);
    samples.clear();
    Some(samples)
}

fn eligible(order: &OrderText) -> Option<&[u8]> {
    if matches!(
        order.operation_mode,
        ModeSynthesis::Spelling(SpellingMode::Phonetic(_))
    ) || !(1..=TEXT_MAXIMUM).contains(&order.spoken_text.sequence_length)
    {
        return None;
    }
    order
        .spoken_text
        .bytes
        .get(..order.spoken_text.sequence_length)
}

/// Orders for which the worker recovered PCM from the cache since its startup.
#[must_use]
pub fn hits_cache_espeak(engine: &Espeak) -> u64 {
    engine
        .shared_value
        .metrics
        .hits_cache
        .load(Ordering::Relaxed)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use concurrency::CounterGeneration;

    use super::*;

    fn order(spoken_text: &str) -> OrderText {
        OrderText::new_instance(
            1,
            spoken_text,
            CounterGeneration::new_item().current_item(),
            ModeSynthesis::TextContent,
        )
        .unwrap()
    }

    #[test]
    fn discards_excess_pcm_and_evicts_oldest_input_first() {
        let mut cache = CacheEspeak::new_instance().unwrap();
        let old_item = order("primera");
        cache
            .begin_operation(&old_item)
            .unwrap()
            .add_to_end(&vec![3; SAMPLES_MAXIMUM + 1]);
        cache.store_value(&old_item);
        assert!(cache.look_up(&old_item).is_none());

        cache.begin_operation(&old_item).unwrap().add_to_end(&[4]);
        cache.store_value(&old_item);
        assert_eq!(cache.look_up(&old_item), Some(&[4][..]));
        for number in 0..ENTRIES {
            let following = order(&number.to_string());
            cache.begin_operation(&following).unwrap().add_to_end(&[4]);
            cache.store_value(&following);
        }
        assert!(cache.look_up(&old_item).is_none());
        assert_eq!(cache.look_up(&order("0")), Some(&[4][..]));
        cache.invalidate();
        assert!(cache.look_up(&order("0")).is_none());
    }
}
