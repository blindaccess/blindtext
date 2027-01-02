//! the end that reads, inside the audio callback: fills the output with the current generation and
//! discards all the obsolete at once.
//!
//! on seeing a new generation, the processor walks the ring skipping the blocks of the cut voice
//! (up to the ring capacity) and, in that same callback, copies the new blocks that are already
//! there. the synthetic tail of the cut (`FadeMono`) comes out first and without a gap: the old
//! voice fades out in a few milliseconds and the new one enters in the same cycle, with no silent
//! cycle between the two. if there are no new blocks yet, that cycle comes out silent after the
//! tail.

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use concurrency::{Consumer, MarkGeneration, Reading};

use super::padding::{Padding, classify_padding};
use super::policy::{encode_policy, read_policy_effective};
use super::{
    ControlAudio, ErrorStreamAudio, PolicyCallback, ProcessingBlock, Scheduling, SummaryAudio,
};
use crate::mono_fade::FadeMono;

/// single consumer; must be destroyed outside the audio callback.
pub struct ProcessorAudio<const N: usize> {
    pub(super) control: ControlAudio,
    consumer: Consumer<ProcessingBlock<N>>,
    partial: Option<(ProcessingBlock<N>, usize)>,
    buffer_capacity: usize,
    pub(super) observed: Option<MarkGeneration>,
    fade: FadeMono,
    pub(super) wake: Option<std::thread::Thread>,
    /// stream frequency, in samples per second, to judge whether a callback arrives late; with
    /// zero, late callbacks are not counted.
    frequency: u32,
    /// monotonic time of the previous callback, to measure the interval between callbacks.
    /// When the last block was asked, and its frames.
    previous: Option<(Instant, usize)>,
    /// the generation changed in this call; it resets at the start of each one.
    generation_changed: bool,
    /// the callback has already published its thread's policy; only it writes it.
    policy_read: bool,
}

impl<const N: usize> ProcessorAudio<N> {
    pub(super) fn new(
        control: ControlAudio,
        consumer: Consumer<ProcessingBlock<N>>,
        buffer_capacity: usize,
    ) -> Self {
        let observed = control.generation_current();
        Self {
            control,
            consumer,
            partial: None,
            buffer_capacity,
            observed,
            fade: FadeMono::new(),
            wake: None,
            frequency: 0,
            previous: None,
            generation_changed: false,
            policy_read: false,
        }
    }

    /// sets the stream frequency, in samples per second, with which the quantum size requested by
    /// the graph is passed in time. without this, late callbacks are not counted.
    #[must_use]
    pub const fn with_frequency(mut self, frequency: u32) -> Self {
        self.frequency = frequency;
        self
    }

    /// configures the fade before handing the processor to the backend. zero keeps the direct cut;
    /// from 2 to 4096 samples attenuate output and input. the duration in time depends on the
    /// stream frequency, which is not measured here.
    ///
    /// # Errors
    /// returns an error for a duration of one or greater than 4096 samples.
    pub fn with_fade_cutoff(mut self, samples: usize) -> Result<Self, ErrorStreamAudio> {
        if samples == 1 || samples > 4096 {
            return Err(ErrorStreamAudio::DurationFadeInvalidates);
        }
        self.fade.configure(samples);
        Ok(self)
    }

    /// withdraws a block from the ring and counts it for the producer's lead.
    fn receive_block(&mut self) -> Reading<ProcessingBlock<N>> {
        let reading = self.consumer.receive();
        if matches!(reading, Reading::Element(_)) {
            self.control.0.incoming.fetch_add(1, Ordering::Release);
        }
        reading
    }

    /// invalidates and drains previous work after stopping the callback. keeps the first block that
    /// already belongs to the current generation. the drain is bounded by the ring capacity and by
    /// a partial.
    /// # Errors
    /// if the generation is exhausted, clears the output state and returns the exhaustion.
    pub fn discard_for_reconnection(&mut self) -> Result<usize, ErrorStreamAudio> {
        let cutoff = self.control.cut_off();
        let mut dropped_items = 0usize;
        if let Some((block_segment, item_position)) = self.partial.take() {
            if self.control.generation_current() == Some(block_segment.mark) {
                self.partial = Some((block_segment, item_position));
            } else {
                dropped_items = block_segment.sequence_length.saturating_sub(item_position);
            }
        }
        if self.partial.is_none() {
            dropped_items = dropped_items.saturating_add(self.drain_obsolete());
        }
        self.observed = self.control.generation_current();
        self.fade.mute_audio();
        // another thread will ask for the blocks, with a policy of its own
        self.policy_read = false;
        self.control.0.policy.store(0, Ordering::Relaxed);
        self.previous = None;
        if cutoff.is_ok() {
            Ok(dropped_items)
        } else {
            Err(ErrorStreamAudio::GenerationExhausted)
        }
    }

    /// withdraws blocks up to the first current one, which stays as the partial; returns the stale
    /// samples discarded.
    fn drain_obsolete(&mut self) -> usize {
        let mut dropped_items = 0usize;
        for _ in 0..self.buffer_capacity {
            let Reading::Element(block_segment) = self.receive_block() else {
                break;
            };
            if self.control.generation_current() == Some(block_segment.mark) {
                self.partial = Some((block_segment, 0));
                break;
            }
            dropped_items = dropped_items.saturating_add(block_segment.sequence_length);
        }
        dropped_items
    }

    fn observe_generation(&mut self, current: Option<MarkGeneration>) {
        if self.observed != current {
            self.observed = current;
            self.generation_changed = true;
            if current.is_none() {
                // exhaustion is terminal: do not keep a synthetic tail.
                self.fade.mute_audio();
            } else {
                self.fade.cut_off();
            }
        }
    }

    /// checks the generation and writes into the prefix of `destination` the synthetic tail of the cut,
    /// if there is one. returns how many samples it wrote.
    fn queue_of_cutoff(&mut self, destination: &mut [f32]) -> usize {
        self.observe_generation(self.control.generation_current());
        self.fade.fill_output_cutoff(destination)
    }

    /// makes sure there is a partial block to copy. `false` if there is nothing more to do: empty
    /// ring, closed producer or spent budget.
    fn bring_block(&mut self, budget: &mut usize, summary: &mut SummaryAudio) -> bool {
        if self.partial.is_some() {
            return true;
        }
        if *budget == 0 {
            return false;
        }
        *budget -= 1;
        match self.receive_block() {
            Reading::Element(block_segment) => {
                self.partial = Some((block_segment, 0));
                true
            }
            Reading::Blank => false,
            Reading::Disconnected => {
                summary.disconnected = true;
                false
            }
        }
    }

    /// copies the partial into `destination` if its generation is the current one; if not, discards it.
    /// returns how many samples it copied.
    fn copy_partial(
        &mut self,
        current: Option<MarkGeneration>,
        destination: &mut [f32],
        summary: &mut SummaryAudio,
    ) -> usize {
        let Some((block_segment, item_position)) = self.partial.as_mut() else {
            return 0;
        };
        if current != Some(block_segment.mark) {
            summary.dropped_items = summary
                .dropped_items
                .saturating_add(block_segment.sequence_length - *item_position);
            self.partial = None;
            return 0;
        }
        let quantity = (block_segment.sequence_length - *item_position).min(destination.len());
        self.fade.copy_contents(
            &block_segment.samples[*item_position..*item_position + quantity],
            &mut destination[..quantity],
        );
        *item_position += quantity;
        summary.copied_items += quantity;
        if *item_position == block_segment.sequence_length {
            self.partial = None;
        }
        quantity
    }

    /// Whether a cut has come since the last samples that were given.
    #[must_use]
    pub fn is_cut(&self) -> bool {
        self.observed.is_some() && self.control.generation_current() != self.observed
    }

    /// fills the mono destination; copied counts current entries, even those attenuated to zero.
    /// the synthetic fade samples occupy output without counting as copied. limits the reads even
    /// if the producer fills the tail concurrently.
    pub fn execute_processing(&mut self, output_result: &mut [f32]) -> SummaryAudio {
        self.publish_policy();
        // a single read of the monotonic clock per callback, at the start: it measures the interval
        // between callbacks to know whether the graph lost a cycle.
        let begun = Instant::now();
        self.generation_changed = false;
        // looked at before the ring: a phrase that is noted later had nothing here to be missed
        let was_pending = self.is_phrase_pending();
        self.fill_block(output_result, (begun, was_pending))
    }

    /// Fills the destination with what the ring has now, and counts the gap of a phrase that goes on.
    fn fill_block(
        &mut self,
        output_result: &mut [f32],
        (begun, was_pending): (Instant, bool),
    ) -> SummaryAudio {
        output_result.fill(0.0);
        let mut summary = SummaryAudio::default();
        let mut cursor = 0;
        let mut budget = self
            .buffer_capacity
            .saturating_add(output_result.len().div_ceil(N));
        while cursor < output_result.len() {
            cursor += self.queue_of_cutoff(&mut output_result[cursor..]);
            if cursor == output_result.len() || !self.bring_block(&mut budget, &mut summary) {
                break;
            }
            // re-reading after receiving avoids discarding a new mark that arrived between reads.
            // do not retry without progress: the ramp fills the destination or a block is consumed.
            let current = self.control.generation_current();
            self.observe_generation(current);
            cursor += self.fade.fill_output_cutoff(&mut output_result[cursor..]);
            if cursor == output_result.len() {
                break;
            }
            let copied_items =
                self.copy_partial(current, &mut output_result[cursor..], &mut summary);
            note_first_no_null(
                &mut summary,
                &output_result[cursor..cursor + copied_items],
                cursor,
            );
            cursor += copied_items;
        }
        let there_was_silence = cursor < output_result.len();
        if there_was_silence {
            self.fade.register_silence();
            self.note_padding(output_result.len() - cursor);
        }
        summary.generation_changed = self.generation_changed;
        self.note_callback(
            begun,
            output_result.len(),
            // a phrase that began in this same block has already sounded
            there_was_silence && (was_pending || summary.copied_items > 0),
            summary.disconnected,
        );
        summary
    }

    /// Counts the samples of silence that complete a callback.
    fn note_padding(&self, samples: usize) {
        let padding = u64::try_from(samples).unwrap_or(u64::MAX);
        let count = &self.control.0.samples_of_padding;
        count.fetch_add(padding, Ordering::Relaxed);
    }

    /// Whether the phrase of now still has something to write.
    fn is_phrase_pending(&self) -> bool {
        let current = self.control.generation_current();
        current.is_some_and(|mark| self.control.0.phrase_pending.has(mark))
    }

    /// notes the callback in the defect counters. it only reads and writes relaxed atomics and
    /// compares two times: it does not reserve, does not block and does not write logs.
    fn note_callback(
        &mut self,
        begun: Instant,
        pictures: usize,
        there_was_silence: bool,
        disconnected: bool,
    ) {
        if self.control.0.rested.swap(false, Ordering::Relaxed) {
            self.previous = None;
        }
        let is_late = is_block_late(self.previous, begun, self.frequency);
        self.control
            .0
            .late_items
            .fetch_add(u64::from(is_late), Ordering::Relaxed);
        self.previous = Some((begun, pictures));
        let pending = self.is_phrase_pending();
        if classify_padding(there_was_silence, pending, disconnected) == Padding::Subrun {
            self.control.0.subruns.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// publishes, once and at the first callback, the thread's policy to the control. two kernel
    /// queries and one relaxed atomic write: it does not reserve, does not block and does not write
    /// logs. if the query fails, the policy stays unknown, so whoever reads it knows the callback
    /// ran.
    fn publish_policy(&mut self) {
        if self.policy_read {
            return;
        }
        self.policy_read = true;
        let policy = read_policy_effective().unwrap_or(PolicyCallback {
            scheduling: Scheduling::Unrecognized,
            precedence: 0,
        });
        self.control
            .0
            .policy
            .store(encode_policy(policy), Ordering::Relaxed);
    }
}

/// one and a half times, as an exact fraction: the cut is judged without floating point.
const NUMERATOR_LATE: u128 = 3;
const DENOMINATOR_LATE: u128 = 2;

/// tells whether a block ended much later than its own frames, whatever the next one asks.
fn is_block_late(previous: Option<(Instant, usize)>, now: Instant, frequency: u32) -> bool {
    previous.is_some_and(|(begun, frames)| {
        interval_late(now.saturating_duration_since(begun), frames, frequency)
    })
}

/// `true` if `interval` exceeds one and a half times the period of the quantum the graph has just
/// requested: `pictures` samples at `frequency`. with a zero frequency or zero frames, it cannot be
/// judged.
fn interval_late(interval: Duration, pictures: usize, frequency: u32) -> bool {
    threshold_late(pictures, frequency).is_some_and(|threshold| interval > threshold)
}

/// one and a half times the period of `pictures` samples at `frequency`, in time.
fn threshold_late(pictures: usize, frequency: u32) -> Option<Duration> {
    if pictures == 0 || frequency == 0 {
        return None;
    }
    let pictures = u128::try_from(pictures).ok()?;
    let nanos =
        pictures * NUMERATOR_LATE * 1_000_000_000 / (DENOMINATOR_LATE * u128::from(frequency));
    Some(Duration::from_nanos(
        u64::try_from(nanos).unwrap_or(u64::MAX),
    ))
}

/// if there is none yet, notes the position of the first non-zero sample of `copied_items`, which
/// starts at `startup_state` within the output. without reserves: it walks at most what was copied.
fn note_first_no_null(summary: &mut SummaryAudio, copied_items: &[f32], startup_state: usize) {
    if summary.first_no_null.is_none() {
        summary.first_no_null = copied_items
            .iter()
            .position(|demonstration| *demonstration != 0.0)
            .map(|item_index| startup_state + item_index);
    }
}

#[cfg(target_os = "linux")]
impl<const N: usize> ffi_pipewire::ProcessAudio for ProcessorAudio<N> {
    fn execute_processing(&mut self, output_result: &mut [f32]) {
        let _ = self.process_and_notify(output_result);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::*;

    // The first block of a phrase comes when the callback has already found nothing. That is no cut, and
    // the next gap of the same phrase is one.
    #[test]
    fn the_silence_before_a_phrase_is_not_a_subrun() {
        use application_layer::AudioOutput as _;

        let (control, mut producer, mut processor) =
            super::super::create_stream_audio::<2>(4).unwrap();
        let mark = control.current().unwrap();
        producer.prepare_generation(&mark).unwrap();
        let (was_pending, there_was_silence) = (processor.is_phrase_pending(), true);
        assert_eq!(producer.author(&[1., 1.]), Ok(2));
        let is_gap = there_was_silence && was_pending;
        processor.note_callback(Instant::now(), 2, is_gap, false);
        assert_eq!(control.cuts_audio().subruns, 0);
        let mut output_result = [9.; 2];
        processor.process_and_notify(&mut output_result);
        assert_eq!(control.cuts_audio().subruns, 0);
        processor.process_and_notify(&mut output_result);
        assert_eq!(control.cuts_audio().subruns, 1);
    }

    // The first block comes after the look at the phrase and before the one at the ring. It sounds and ends
    // in the middle of the callback, which is a cut, and nothing of it is one if it comes too late.
    #[test]
    fn a_phrase_that_begins_and_stops_in_one_block_is_a_subrun() {
        use application_layer::AudioOutput as _;

        for (is_late, expected) in [(false, 1), (true, 0)] {
            let (control, mut producer, mut processor) =
                super::super::create_stream_audio::<2>(4).unwrap();
            let mark = control.current().unwrap();
            producer.prepare_generation(&mark).unwrap();
            let before = (Instant::now(), processor.is_phrase_pending());
            if !is_late {
                assert_eq!(producer.author(&[1., 1.]), Ok(2));
            }
            let mut output = [9.; 4];
            let summary = processor.fill_block(&mut output, before);
            assert_eq!(summary.copied_items, if is_late { 0 } else { 2 });
            if is_late {
                assert_eq!(producer.author(&[1., 1.]), Ok(2));
            }
            assert_eq!(control.cuts_audio().subruns, expected);
        }
    }

    // A writer that is held between its block and its note is overtaken by a cut of the keyboard.
    #[test]
    fn the_note_of_a_cut_phrase_is_not_a_subrun() {
        use application_layer::AudioOutput as _;

        let (control, mut producer, mut processor) =
            super::super::create_stream_audio::<2>(4).unwrap();
        let old = control.current().unwrap();
        producer.prepare_generation(&old).unwrap();
        assert_eq!(producer.author(&[1., 1.]), Ok(2));
        let new = control.cut_off().unwrap();
        control.0.phrase_pending.put(old.generation);
        let mut output_result = [9.; 4];
        processor.process_and_notify(&mut output_result);
        assert_eq!((output_result, control.cuts_audio().subruns), ([0.; 4], 0));
        // the same gap in the phrase that is still being written is a defect
        producer.prepare_generation(&new).unwrap();
        assert_eq!(producer.author(&[1., 1.]), Ok(2));
        processor.process_and_notify(&mut output_result);
        assert_eq!(control.cuts_audio().subruns, 1);
    }

    // Each block lasts what it asked for, not what the next one asks.
    #[test]
    fn a_change_of_period_is_not_a_delay() {
        let start = Instant::now();
        let after = start + Duration::from_millis(20);
        assert!(!is_block_late(Some((start, 960)), after, 48_000));
        assert!(is_block_late(Some((start, 240)), after, 48_000));
        assert!(!is_block_late(None, after, 48_000));
    }

    #[test]
    fn interval_over_one_and_a_half_quanta_is_late() {
        // 470 samples at 22,050 Hz are 21.3 ms; one and a half times that is 31,972,789 ns.
        let threshold = threshold_late(470, 22_050).unwrap();
        assert_eq!(threshold, Duration::from_nanos(31_972_789));
        assert!(!interval_late(threshold, 470, 22_050));
        assert!(interval_late(
            threshold + Duration::from_nanos(1),
            470,
            22_050
        ));
    }

    #[test]
    fn missing_rate_or_frames_disables_late_classification() {
        assert_eq!(threshold_late(470, 0), None);
        assert_eq!(threshold_late(0, 22_050), None);
        assert!(!interval_late(Duration::from_secs(1), 470, 0));
    }
}
