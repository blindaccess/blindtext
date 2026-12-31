//! bounded mono transport, with optional fade and bridge to the `PipeWire` callback.
//!
//! the marks must come from the control of this same stream and session. a concurrent cut with a
//! copy may become visible in the next block or call. to cancel, the control cuts and the producer
//! explicitly prepares the new mark before sending another job; the previous job keeps its stale
//! mark. no latency is guaranteed: the backend determines when the next cycle happens.
//!
//! cut in the same cycle: with `ProducerAudio::with_lead_maximum` the producer never has more
//! than that current audio ahead of the callback (see `lead`), so after a cut there is always
//! room for the new phrase. the callback (`consumption`) skips all the obsolete at once and, in that
//! same cycle, copies the new blocks that are already after the synthetic tail of the cut.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

#[cfg(test)]
use application_layer::AudioOutput;
use application_layer::CutoffImmediate;

use concurrency::{CounterGeneration, MarkGeneration, MarkSlot, create_ring};

mod consumption;
mod error;
mod lead;
mod padding;
mod policy;
mod producer;
mod space;

pub use consumption::ProcessorAudio;
pub use error::ErrorStreamAudio;
pub use policy::{PolicyCallback, Scheduling};
pub use producer::ProducerAudio;
use space::NoticeSpace;

struct State {
    generation: CounterGeneration,
    exhausted: AtomicBool,
    space: NoticeSpace,
    /// blocks that the consumer withdrew from the ring, current or obsolete; only it writes it.
    incoming: AtomicU64,
    /// the phrase of which the writer still has samples to deliver, by its generation: the producer
    /// writes it and the callback reads it to tell an underrun apart from the end of the phrase. a cut
    /// may come between the block and its note, which is then of an old generation.
    phrase_pending: MarkSlot,
    /// callbacks that filled with silence while having an unfinished current phrase.
    subruns: AtomicU64,
    /// callbacks that arrived more than once and a half the quantum period after the previous one.
    late_items: AtomicU64,
    /// the callback thread's policy, encoded; zero while the callback has not run.
    policy: AtomicU64,
    /// samples written by the producer that the callback has not yet withdrawn, at the last block.
    depth_current: AtomicU64,
    /// the maximum of that depth across the whole session.
    depth_maximum: AtomicU64,
    /// blocks that the producer sent with all their samples at zero.
    blocks_in_zero: AtomicU64,
    /// silence samples that the callback had to write for lack of current ones.
    samples_of_padding: AtomicU64,
    /// The output rested on purpose, so the next callback is not a late one.
    rested: AtomicBool,
}

/// shareable control of the stream. the marks are only valid for this session.
#[derive(Clone)]
pub struct ControlAudio(Arc<State>);

/// mark bound to a stream and its session; keeps its identity while it exists.
#[derive(Clone)]
pub struct MarkAudio {
    current_status: Arc<State>,
    generation: MarkGeneration,
}

impl MarkAudio {
    /// the generation of the mark, to compare it from another thread.
    #[must_use]
    pub const fn generation(&self) -> MarkGeneration {
        self.generation
    }
}

impl ControlAudio {
    fn generation_current(&self) -> Option<MarkGeneration> {
        if self.0.exhausted.load(Ordering::Acquire) {
            None
        } else {
            let mark = self.0.generation.current_item();
            if self.0.exhausted.load(Ordering::Acquire) {
                None
            } else {
                Some(mark)
            }
        }
    }

    /// captures a mark to prepare a job of this session.
    #[must_use]
    pub fn current_item(&self) -> Option<MarkAudio> {
        self.generation_current().map(|generation| MarkAudio {
            current_status: Arc::clone(&self.0),
            generation,
        })
    }

    /// checks that the mark is still current and belongs to this stream.
    #[must_use]
    pub fn is_up_to_date(&self, mark: &MarkAudio) -> bool {
        Arc::ptr_eq(&self.0, &mark.current_status)
            && self.generation_current() == Some(mark.generation)
    }

    /// whether nothing was cut since this generation.
    #[must_use]
    pub fn is_generation_current(&self, generation: MarkGeneration) -> bool {
        self.generation_current() == Some(generation)
    }

    /// invalidates the previous job; exhaustion turns the stream off permanently. each explicit
    /// call represents a new cut event.
    ///
    /// # Errors
    /// returns an error if the generations are exhausted.
    pub fn cut_off(&self) -> Result<MarkAudio, ErrorStreamAudio> {
        if self.0.exhausted.load(Ordering::Acquire) {
            return Err(ErrorStreamAudio::GenerationExhausted);
        }
        // the cut invalidates the phrase in progress: the silence that follows is not an underrun.
        self.0.phrase_pending.clear();
        if let Some(generation) = self.0.generation.move_ahead() {
            Ok(MarkAudio {
                current_status: Arc::clone(&self.0),
                generation,
            })
        } else {
            self.0.exhausted.store(true, Ordering::Release);
            Err(ErrorStreamAudio::GenerationExhausted)
        }
    }

    /// what the callback counted as a defect, to read from outside the callback when the stream has
    /// already stopped. it is not reset: it never goes down.
    #[must_use]
    pub fn cuts_audio(&self) -> CutsAudio {
        CutsAudio {
            subruns: self.0.subruns.load(Ordering::Relaxed),
            late_items: self.0.late_items.load(Ordering::Relaxed),
            depth_maximum: self.0.depth_maximum.load(Ordering::Relaxed),
            blocks_in_zero: self.0.blocks_in_zero.load(Ordering::Relaxed),
            samples_of_padding: self.0.samples_of_padding.load(Ordering::Relaxed),
        }
    }

    /// Tells the callback that the time without sound was a rest.
    pub fn note_rest(&self) {
        self.0.rested.store(true, Ordering::Relaxed);
    }

    /// the room that the current blocks took ahead of the callback in the last one sent, in samples.
    /// a block that is not full counts whole.
    #[must_use]
    pub fn depth(&self) -> u64 {
        self.0.depth_current.load(Ordering::Relaxed)
    }

    /// the effective policy and priority of the callback thread, if it already ran and published
    /// them.
    #[must_use]
    pub fn policy_thread(&self) -> Option<PolicyCallback> {
        policy::decode_policy(self.0.policy.load(Ordering::Relaxed))
    }
}

impl CutoffImmediate for ControlAudio {
    type Error = ErrorStreamAudio;

    fn cut_off(&self) -> Result<(), Self::Error> {
        ControlAudio::cut_off(self).map(|_| ())
    }
}

struct ProcessingBlock<const N: usize> {
    mark: MarkGeneration,
    sequence_length: usize,
    samples: [f32; N],
}

/// the audio defects the callback counts. an audio cut is a defect, not a statistical datum;
/// neither of the two is averaged with latency.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct CutsAudio {
    /// callbacks that filled with silence while having an unfinished current phrase: a gap was
    /// heard in the middle of what was being said. it does not count the silence of a finished
    /// phrase, that of a stream with nothing to say, or that of a cut requested by the user.
    pub subruns: u64,
    /// callbacks that arrived more than one and a half times the quantum period after the previous
    /// one: the graph lost a cycle, and that is heard as a cut.
    pub late_items: u64,
    /// the maximum room that the current blocks took ahead of the callback, in samples.
    pub depth_maximum: u64,
    /// blocks that the producer sent entirely at zero.
    pub blocks_in_zero: u64,
    /// silence samples that the callback wrote for lack of current ones.
    pub samples_of_padding: u64,
}

/// result of a call; discarded counts stale pending samples.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct SummaryAudio {
    pub copied_items: usize,
    pub dropped_items: usize,
    pub disconnected: bool,
    /// position, within this call's output, of the first sample copied from the current generation
    /// that came out non-zero (with the input fade already applied). it is the first frame heard:
    /// the copied ones before it are silence.
    pub first_no_null: Option<usize>,
    /// the generation changed during this call: there was a cut before copying. the callback uses
    /// it to mark the first frame that no longer belongs to the cut phrase.
    pub generation_changed: bool,
}

/// creates the control, the producer and the processor. `N` has to be between 1 and 4096.
///
/// # Errors
/// returns an error if the block size or the ring capacity are not valid.
pub fn create_stream_audio<const N: usize>(
    buffer_capacity: usize,
) -> Result<(ControlAudio, ProducerAudio<N>, ProcessorAudio<N>), ErrorStreamAudio> {
    if !(1..=4096).contains(&N) {
        return Err(ErrorStreamAudio::SizeBlockInvalid);
    }
    let (producer, consumer) = create_ring(buffer_capacity).map_err(ErrorStreamAudio::Ring)?;
    let control = ControlAudio(Arc::new(State {
        generation: CounterGeneration::new(),
        exhausted: AtomicBool::new(false),
        space: NoticeSpace::default(),
        incoming: AtomicU64::new(0),
        phrase_pending: MarkSlot::default(),
        subruns: AtomicU64::new(0),
        late_items: AtomicU64::new(0),
        policy: AtomicU64::new(0),
        depth_current: AtomicU64::new(0),
        depth_maximum: AtomicU64::new(0),
        blocks_in_zero: AtomicU64::new(0),
        samples_of_padding: AtomicU64::new(0),
        rested: AtomicBool::new(false),
    }));
    Ok((
        control.clone(),
        ProducerAudio::new(control.clone(), producer),
        ProcessorAudio::new(control, consumer, buffer_capacity),
    ))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::*;

    #[test]
    fn fragments_input_and_preserves_partial_data() {
        let (control, mut producer, mut processor) = create_stream_audio::<3>(3).unwrap();
        producer
            .prepare_generation(&control.current_item().unwrap())
            .unwrap();
        assert_eq!(producer.author(&[1., 2., 3., 4., 5.]), Ok(5));
        let mut output_result = [0.; 2];
        assert_eq!(
            processor
                .execute_processing(&mut output_result)
                .copied_items,
            2
        );
        assert_eq!(output_result, [1., 2.]);
        let mut output_result = [0.; 4];
        assert_eq!(
            processor
                .execute_processing(&mut output_result)
                .copied_items,
            3
        );
        assert_eq!(output_result, [3., 4., 5., 0.]);
    }

    #[test]
    fn full_queue_accepts_only_prefix() {
        let (control, mut producer, mut processor) = create_stream_audio::<2>(1).unwrap();
        producer
            .prepare_generation(&control.current_item().unwrap())
            .unwrap();
        assert_eq!(producer.author(&[1., 2., 3.]), Ok(2));
        assert_eq!(producer.author(&[3.]), Ok(0));
        let mut output_result = [0.; 2];
        processor.execute_processing(&mut output_result);
        assert_eq!(output_result, [1., 2.]);
        // a silent block counts once it is sent, and not each time that it is tried
        assert_eq!(producer.author(&[1., 1.]), Ok(2));
        for _ in 0..2 {
            assert_eq!(producer.author(&[0., 0.]), Ok(0));
        }
        assert_eq!(control.0.blocks_in_zero.load(Ordering::Relaxed), 0);
        processor.execute_processing(&mut output_result);
        assert_eq!(producer.author(&[0., 0.]), Ok(2));
        assert_eq!(control.0.blocks_in_zero.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn cutoff_discards_partial_and_queue_and_requires_new_work() {
        let (control, mut producer, mut processor) = create_stream_audio::<2>(3).unwrap();
        let old_item = control.current_item().unwrap();
        producer.prepare_generation(&old_item).unwrap();
        assert_eq!(producer.author(&[1., 2., 3., 4.]), Ok(4));
        let mut output_result = [0.; 1];
        processor.execute_processing(&mut output_result);
        assert_eq!(output_result, [1.]);
        let new_instance = control.cut_off().unwrap();
        assert_eq!(
            producer.author(&[5.]),
            Err(ErrorStreamAudio::GenerationObsolete)
        );
        assert_eq!(
            producer.prepare_generation(&old_item),
            Err(ErrorStreamAudio::GenerationObsolete)
        );
        producer.prepare_generation(&new_instance).unwrap();
        assert_eq!(producer.author(&[5.]), Ok(1));
        let mut output_result = [9.; 3];
        let summary = processor.execute_processing(&mut output_result);
        assert_eq!(output_result, [5., 0., 0.]);
        assert_eq!(summary.dropped_items, 3);
    }

    #[test]
    fn shutdown_drains_and_empty_output_does_not_consume() {
        let (control, mut producer, mut processor) = create_stream_audio::<2>(1).unwrap();
        producer
            .prepare_generation(&control.current_item().unwrap())
            .unwrap();
        producer.author(&[1.]).unwrap();
        drop(producer);
        assert_eq!(
            processor.execute_processing(&mut []),
            SummaryAudio::default()
        );
        let mut output_result = [0.; 2];
        let summary = processor.execute_processing(&mut output_result);
        assert_eq!(output_result, [1., 0.]);
        assert!(summary.disconnected);
    }

    #[test]
    fn validates_configuration_and_consumer_shutdown() {
        assert!(matches!(
            create_stream_audio::<0>(1),
            Err(ErrorStreamAudio::SizeBlockInvalid)
        ));
        assert!(matches!(
            create_stream_audio::<4097>(1),
            Err(ErrorStreamAudio::SizeBlockInvalid)
        ));
        assert!(matches!(
            create_stream_audio::<2>(0),
            Err(ErrorStreamAudio::Ring(_))
        ));
        let (control, mut producer, processor) = create_stream_audio::<2>(1).unwrap();
        producer
            .prepare_generation(&control.current_item().unwrap())
            .unwrap();
        drop(processor);
        assert_eq!(
            producer.author(&[1.]),
            Err(ErrorStreamAudio::ConsumerDisconnected)
        );
    }
    #[test]
    fn marker_from_another_stream_is_invalid() {
        let (other_item, _, _) = create_stream_audio::<2>(1).unwrap();
        let (control, mut producer, _) = create_stream_audio::<2>(1).unwrap();
        let mark_foreign = other_item.current_item().unwrap();
        assert!(!control.is_up_to_date(&mark_foreign));
        let previous = control.current_item().unwrap();
        assert!(control.is_up_to_date(&previous));
        let current_item = control.cut_off().unwrap();
        assert!(!control.is_up_to_date(&previous));
        assert!(control.is_up_to_date(&current_item));
        assert_eq!(
            producer.prepare_generation(&mark_foreign),
            Err(ErrorStreamAudio::GenerationObsolete)
        );
        drop(other_item);
        assert_eq!(
            producer.prepare_generation(&mark_foreign),
            Err(ErrorStreamAudio::GenerationObsolete)
        );
        producer
            .prepare_generation(&control.current_item().unwrap())
            .unwrap();
    }

    #[test]
    fn port_cutoff_is_idempotent_for_same_work() {
        let (control, mut producer, _) = create_stream_audio::<2>(1).unwrap();
        producer.cut_off().unwrap();
        let starting = control.generation_current();
        producer
            .prepare_generation(&control.current_item().unwrap())
            .unwrap();
        producer.cut_off().unwrap();
        let cut_operation = control.generation_current();
        assert_ne!(starting, cut_operation);
        producer.cut_off().unwrap();
        assert_eq!(control.generation_current(), cut_operation);
        producer
            .prepare_generation(&control.current_item().unwrap())
            .unwrap();
        producer.cut_off().unwrap();
        assert_ne!(control.generation_current(), cut_operation);
    }

    #[test]
    fn nonfinite_input_is_rejected_but_empty_input_needs_no_setup() {
        let (control, mut producer, mut processor) = create_stream_audio::<2>(2).unwrap();
        assert_eq!(producer.author(&[]), Ok(0));
        assert_eq!(
            producer.author(&[1.]),
            Err(ErrorStreamAudio::GenerationNoPrepared)
        );
        producer
            .prepare_generation(&control.current_item().unwrap())
            .unwrap();
        for invalidates in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(
                producer.author(&[1., 2., invalidates]),
                Err(ErrorStreamAudio::SampleNoFinite)
            );
        }
        let mut output_result = [7.; 3];
        assert_eq!(
            processor
                .execute_processing(&mut output_result)
                .copied_items,
            0
        );
        assert_eq!(output_result, [0.; 3]);
    }
    #[test]
    fn explicit_cutoff_supersedes_work_cutoff() {
        let (control, mut producer, _) = create_stream_audio::<2>(1).unwrap();
        producer
            .prepare_generation(&control.current_item().unwrap())
            .unwrap();
        control.cut_off().unwrap();
        let later = control.generation_current();
        producer.cut_off().unwrap();
        assert_eq!(control.generation_current(), later);
    }

    #[test]
    fn exhausted_state_mutes_and_port_cutoff_fails() {
        let (control, mut producer, mut processor) = create_stream_audio::<2>(1).unwrap();
        producer
            .prepare_generation(&control.current_item().unwrap())
            .unwrap();
        producer.author(&[1.]).unwrap();
        control.0.exhausted.store(true, Ordering::Release);
        assert_eq!(
            producer.cut_off(),
            Err(ErrorStreamAudio::GenerationExhausted)
        );
        let mut output_result = [1.];
        assert_eq!(
            processor
                .execute_processing(&mut output_result)
                .dropped_items,
            1
        );
        assert_eq!(output_result, [0.]);
    }

    #[test]
    fn shared_cutoff_invalidates_pending_audio_and_preserves_error() {
        let (control, mut producer, mut processor) = create_stream_audio::<2>(1).unwrap();
        producer
            .prepare_generation(&control.current_item().unwrap())
            .unwrap();
        producer.author(&[1., 2.]).unwrap();

        assert_eq!(CutoffImmediate::cut_off(&control), Ok(()));
        assert_eq!(
            producer.author(&[3.]),
            Err(ErrorStreamAudio::GenerationObsolete)
        );
        let mut output_result = [9.; 2];
        assert_eq!(
            processor
                .execute_processing(&mut output_result)
                .dropped_items,
            2
        );
        assert_eq!(output_result, [0.; 2]);

        control.0.exhausted.store(true, Ordering::Release);
        assert_eq!(
            CutoffImmediate::cut_off(&control),
            Err(ErrorStreamAudio::GenerationExhausted)
        );
    }

    #[test]
    fn silence_with_unfinished_phrase_counts_as_subrun() {
        let (control, mut producer, mut processor) = create_stream_audio::<2>(3).unwrap();
        producer
            .prepare_generation(&control.current_item().unwrap())
            .unwrap();
        assert_eq!(producer.author(&[1., 2., 3.]), Ok(3));
        let mut output_result = [0.; 5];
        processor.execute_processing(&mut output_result);
        assert_eq!(output_result, [1., 2., 3., 0., 0.]);
        assert_eq!(control.cuts_audio().subruns, 1);
    }

    #[test]
    fn silence_after_phrase_end_is_not_counted() {
        let (control, mut producer, mut processor) = create_stream_audio::<2>(3).unwrap();
        producer
            .prepare_generation(&control.current_item().unwrap())
            .unwrap();
        assert_eq!(producer.author(&[1., 2., 3.]), Ok(3));
        producer.finish_phrase();
        let mut output_result = [0.; 5];
        processor.execute_processing(&mut output_result);
        assert_eq!(output_result, [1., 2., 3., 0., 0.]);
        assert_eq!(control.cuts_audio().subruns, 0);
    }

    #[test]
    fn silence_without_written_text_is_not_counted() {
        let (control, _producer, mut processor) = create_stream_audio::<2>(3).unwrap();
        processor.execute_processing(&mut [0.; 4]);
        assert_eq!(control.cuts_audio().subruns, 0);
    }

    #[test]
    fn first_callback_publishes_thread_policy() {
        let (control, _producer, mut processor) = create_stream_audio::<2>(3).unwrap();
        assert_eq!(control.policy_thread(), None);
        processor.execute_processing(&mut [0.; 2]);
        assert!(control.policy_thread().is_some());
    }

    #[test]
    fn requested_cutoff_does_not_count_as_subrun() {
        let (control, mut producer, mut processor) = create_stream_audio::<2>(3).unwrap();
        producer
            .prepare_generation(&control.current_item().unwrap())
            .unwrap();
        assert_eq!(producer.author(&[1., 2.]), Ok(2));
        control.cut_off().unwrap();
        processor.execute_processing(&mut [1.; 4]);
        assert_eq!(control.cuts_audio().subruns, 0);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn pipewire_boundary_discards_old_generation_and_fills_with_silence() {
        let (control, mut producer, mut processor) = create_stream_audio::<2>(3).unwrap();
        let starting = control.current_item().unwrap();
        producer.prepare_generation(&starting).unwrap();
        assert_eq!(producer.author(&[1.0, 2.0, 3.0, 4.0]), Ok(4));

        let mut first_block = [0.0];
        ffi_pipewire::ProcessAudio::execute_processing(&mut processor, &mut first_block);
        assert_eq!(first_block, [1.0]);

        let following = control.cut_off().unwrap();
        producer.prepare_generation(&following).unwrap();
        assert_eq!(producer.author(&[9.0]), Ok(1));

        let mut output_result = [7.0; 3];
        ffi_pipewire::ProcessAudio::execute_processing(&mut processor, &mut output_result);
        assert_eq!(output_result, [9.0, 0.0, 0.0]);
    }
}

#[cfg(test)]
#[path = "audio_stream/tests_fade.rs"]
mod tests_fade;

#[cfg(test)]
mod tests_lead;

#[cfg(test)]
mod tests_first_non_null;
