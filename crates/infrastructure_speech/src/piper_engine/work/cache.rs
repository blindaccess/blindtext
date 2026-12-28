//! Bounded cache of complete announcements, private to each worker.

use super::Order;
use crate::piper::SAMPLES_PER_FRAME;

const ENTRIES: usize = 4;
/// Bytes of a key: most lines of a web page fit.
pub(in crate::piper_engine) const TEXT_MAX: usize = 160;
/// Six seconds of voice at 22,050 Hz. The five areas take 2.6 MB.
const SAMPLES_MAX: usize = 512 * SAMPLES_PER_FRAME;

struct Input {
    spoken_text: [u8; TEXT_MAX],
    length: usize,
    pcm: Vec<f32>,
}

pub(super) struct Cache {
    entries: [Input; ENTRIES],
    following: usize,
    capture: Capture,
}

pub(super) struct Capture {
    pcm: Vec<f32>,
    overflowed: bool,
}

impl Capture {
    /// `false` when the phrase no longer fits.
    pub(super) fn add_to_end(&mut self, samples: &[f32]) -> bool {
        if self.overflowed || samples.len() > SAMPLES_MAX - self.pcm.len() {
            self.overflowed = true;
            return false;
        }
        self.pcm.extend_from_slice(samples);
        true
    }
}

impl Cache {
    pub(super) fn new_instance() -> Self {
        Self {
            entries: std::array::from_fn(|_| Input {
                spoken_text: [0; TEXT_MAX],
                length: 0,
                pcm: Vec::with_capacity(SAMPLES_MAX),
            }),
            following: 0,
            capture: Capture {
                pcm: Vec::with_capacity(SAMPLES_MAX),
                overflowed: false,
            },
        }
    }

    pub(super) fn execute_processing(
        &mut self,
        session: &mut super::Session<'_, '_>,
        order: &Order,
        current_status: &mut super::StateThread<'_>,
        bundle: Option<&crate::package_daniela::PackageDaniela>,
        (ipa, clean, clause): (&mut String, &mut String, &mut String),
    ) -> Result<(), super::ErrorPiperEngine> {
        if let Some(pcm) = self.look_up(order) {
            if order.silent {
                return Ok(());
            }
            let mut startup_state = Some(order.id);
            let _ = super::blocks::write_segment(
                pcm,
                current_status,
                order.mark,
                session.configuration.frequency_hz(),
                &mut startup_state,
            );
            return Ok(());
        }
        if let Some(outcome) = super::clips::publish_value(
            bundle,
            order,
            current_status,
            session.setting.as_deref_mut(),
        ) {
            return outcome;
        }
        let capture = self.begin_operation(order);
        let outcome = session.say(order, current_status, ipa, (clean, clause), capture);
        self.complete(
            order,
            outcome.is_ok() && current_status.is_wanted(order.mark),
        );
        outcome
    }

    fn keycode(order: &Order) -> Option<&[u8]> {
        if order.clip.is_some() || order.length == 0 || order.length > TEXT_MAX {
            return None;
        }
        order.spoken_text.get(..order.length)
    }

    pub(super) fn look_up(&self, order: &Order) -> Option<&[f32]> {
        let keycode = Self::keycode(order)?;
        self.entries
            .iter()
            .find(|e| e.length == keycode.len() && &e.spoken_text[..e.length] == keycode)
            .map(|e| e.pcm.as_slice())
    }

    pub(super) fn begin_operation(&mut self, order: &Order) -> Option<&mut Capture> {
        Self::keycode(order)?;
        self.capture.pcm.clear();
        self.capture.overflowed = false;
        Some(&mut self.capture)
    }

    pub(super) fn complete(&mut self, order: &Order, complete_state: bool) {
        let Some(keycode) = Self::keycode(order) else {
            return;
        };
        // a word without sound is not kept: the next time it may have it
        let is_silent = self.capture.pcm.iter().all(|sample| *sample == 0.0);
        if !complete_state || self.capture.overflowed || is_silent {
            return;
        }
        let input_entry = &mut self.entries[self.following];
        input_entry.spoken_text[..keycode.len()].copy_from_slice(keycode);
        input_entry.length = keycode.len();
        std::mem::swap(&mut input_entry.pcm, &mut self.capture.pcm);
        self.following = (self.following + 1) % ENTRIES;
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;
    use concurrency::CounterGeneration;

    fn order(spoken_text: &str) -> Order {
        let mut order = Order::blank(1, CounterGeneration::new_item().current_item());
        order.length = spoken_text.len();
        order.spoken_text[..order.length].copy_from_slice(spoken_text.as_bytes());
        order
    }

    #[test]
    fn saves_only_complete_bounded_captures() {
        let mut cache = Cache::new_instance();
        let order = order("hola");
        cache.begin_operation(&order).unwrap().add_to_end(&[1.0]);
        cache.complete(&order, false);
        assert!(cache.look_up(&order).is_none());
        cache
            .begin_operation(&order)
            .unwrap()
            .add_to_end(&vec![1.0; SAMPLES_MAX + 1]);
        cache.complete(&order, true);
        assert!(cache.look_up(&order).is_none());
        cache
            .begin_operation(&order)
            .unwrap()
            .add_to_end(&vec![0.5; SAMPLES_MAX]);
        cache.complete(&order, true);
        assert_eq!(cache.look_up(&order).unwrap().len(), SAMPLES_MAX);
        assert!(
            cache
                .begin_operation(&super::test_suite::order(&"x".repeat(TEXT_MAX + 1)))
                .is_none()
        );
    }

    #[test]
    fn a_word_without_sound_is_asked_again() {
        let mut cache = Cache::new_instance();
        let order = order("sí");
        for (samples, is_kept) in [([0.0, 0.0], false), ([0.0, 0.2], true)] {
            cache.begin_operation(&order).unwrap().add_to_end(&samples);
            cache.complete(&order, true);
            assert_eq!(cache.look_up(&order).is_some(), is_kept);
        }
    }

    #[test]
    fn replaces_in_fifo_order_and_compares_exact_bytes() {
        let mut cache = Cache::new_instance();
        for spoken_text in ["uno", "dos", "tres", "cuatro", "cinco"] {
            let order = order(spoken_text);
            cache.begin_operation(&order).unwrap().add_to_end(&[3.0]);
            cache.complete(&order, true);
        }
        assert!(cache.look_up(&order("uno")).is_none());
        assert_eq!(cache.look_up(&order("dos")), Some(&[3.0][..]));
        assert!(cache.look_up(&order("Dos")).is_none());
    }
}
