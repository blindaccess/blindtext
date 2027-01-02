//! PCM of the engine that the output has not accepted yet.

use application_layer::{AudioOutput, ChunkSpeech, CutSpeech, CutoffImmediate, ErrorCutoff};

pub const SIZE_PCM: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureWriting<E> {
    Output(E),
    AcceptanceExceeded,
}

pub struct PcmPending {
    samples: [f32; SIZE_PCM],
    sequence_length: usize,
    item_position: usize,
    completed_record: bool,
}

impl PcmPending {
    pub fn new() -> Self {
        Self {
            samples: [0.0; SIZE_PCM],
            sequence_length: 0,
            item_position: 0,
            completed_record: false,
        }
    }

    pub fn load_data(&mut self, source_object: &[f32], audio_chunk: ChunkSpeech) -> Result<(), ()> {
        if !self.blank()
            || self.completed_record
            || audio_chunk.samples > source_object.len()
            || audio_chunk.samples > self.samples.len()
        {
            return Err(());
        }
        self.samples[..audio_chunk.samples].copy_from_slice(&source_object[..audio_chunk.samples]);
        self.sequence_length = audio_chunk.samples;
        self.item_position = 0;
        self.completed_record = audio_chunk.completed_record;
        Ok(())
    }

    pub fn discard_item(&mut self) -> usize {
        let pending_items = self.sequence_length - self.item_position;
        self.sequence_length = 0;
        self.item_position = 0;
        self.completed_record = false;
        pending_items
    }

    pub fn remaining(&self) -> &[f32] {
        &self.samples[self.item_position..self.sequence_length]
    }

    pub fn blank(&self) -> bool {
        self.item_position == self.sequence_length
    }

    pub fn finished_job(&self) -> bool {
        self.completed_record && self.blank()
    }

    pub fn author<S: AudioOutput>(
        &mut self,
        output_result: &mut S,
    ) -> Result<usize, FailureWriting<S::Error>> {
        let remaining = self.remaining();
        let accepted_items = output_result
            .author(remaining)
            .map_err(FailureWriting::Output)?;
        if accepted_items > remaining.len() {
            return Err(FailureWriting::AcceptanceExceeded);
        }
        self.item_position += accepted_items;
        Ok(accepted_items)
    }
}

// cleaning up before propagating a failure prevents reusing stale pcm when recovering.
pub fn cut_and_clear<V: CutoffImmediate, A: CutoffImmediate>(
    pending: &mut PcmPending,
    voice: &V,
    audio: &A,
) -> Result<usize, ErrorCutoff<V::Error, A::Error>> {
    let outcome = CutSpeech::with_controls(voice, audio);
    let dropped_items = pending.discard_item();
    outcome.map(|()| dropped_items)
}

#[cfg(test)]
mod test_suite {
    use super::*;
    use std::cell::Cell;

    struct OutputFalse {
        approve: [usize; 4],
        calls: usize,
        received_items: [f32; 8],
        quantity: usize,
    }

    impl OutputFalse {
        fn new(approve: [usize; 4]) -> Self {
            Self {
                approve,
                calls: 0,
                received_items: [0.0; 8],
                quantity: 0,
            }
        }
    }

    impl AudioOutput for OutputFalse {
        type Error = ();

        fn author(&mut self, samples: &[f32]) -> Result<usize, Self::Error> {
            let quantity = self.approve[self.calls.min(self.approve.len() - 1)];
            self.calls += 1;
            if quantity <= samples.len() {
                self.received_items[self.quantity..self.quantity + quantity]
                    .copy_from_slice(&samples[..quantity]);
                self.quantity += quantity;
            }
            Ok(quantity)
        }

        fn cut_off(&mut self) -> Result<(), Self::Error> {
            Ok(())
        }
    }

    #[test]
    fn preserves_partial_prefixes_and_zero_without_duplication() {
        let mut pcm = PcmPending::new();
        let source_object = [0.1, 0.2, 0.3, 0.4];
        assert!(
            pcm.load_data(
                &source_object,
                ChunkSpeech {
                    samples: 4,
                    completed_record: false,
                },
            )
            .is_ok()
        );
        let mut output_result = OutputFalse::new([2, 0, 2, 0]);
        assert_eq!(pcm.author(&mut output_result), Ok(2));
        assert_eq!(pcm.remaining(), &[0.3, 0.4]);
        assert_eq!(pcm.author(&mut output_result), Ok(0));
        assert_eq!(pcm.author(&mut output_result), Ok(2));
        assert!(pcm.blank());
        assert_eq!(
            &output_result.received_items[..output_result.quantity],
            &source_object
        );
    }

    #[test]
    fn waits_for_final_acceptance_before_marking_complete() {
        let mut pcm = PcmPending::new();
        let source_object = [0.1, 0.2, 0.3];
        assert!(
            pcm.load_data(
                &source_object,
                ChunkSpeech {
                    samples: 3,
                    completed_record: true,
                },
            )
            .is_ok()
        );
        let mut output_result = OutputFalse::new([1, 2, 2, 0]);
        assert!(!pcm.finished_job());
        assert_eq!(pcm.author(&mut output_result), Ok(1));
        assert!(!pcm.finished_job());
        assert_eq!(pcm.author(&mut output_result), Ok(2));
        assert!(pcm.finished_job());
    }

    #[test]
    fn rejects_acceptance_larger_than_pending_prefix() {
        let mut pcm = PcmPending::new();
        let source_object = [0.1, 0.2];
        assert!(
            pcm.load_data(
                &source_object,
                ChunkSpeech {
                    samples: 2,
                    completed_record: true,
                },
            )
            .is_ok()
        );
        let mut output_result = OutputFalse::new([3, 0, 0, 0]);
        assert_eq!(
            pcm.author(&mut output_result),
            Err(FailureWriting::AcceptanceExceeded)
        );
        assert_eq!(pcm.remaining(), &source_object);
    }
    #[test]
    fn rejects_loading_next_chunk_until_empty_then_preserves_output() {
        let mut pcm = PcmPending::new();
        let first_element = [0.25, 0.5];
        let second_item = [0.75];
        assert!(
            pcm.load_data(
                &first_element,
                ChunkSpeech {
                    samples: 2,
                    completed_record: false,
                },
            )
            .is_ok()
        );
        assert!(
            pcm.load_data(
                &second_item,
                ChunkSpeech {
                    samples: 1,
                    completed_record: true,
                },
            )
            .is_err()
        );
        assert_eq!(pcm.remaining(), &first_element);

        let mut output_result = OutputFalse::new([2, 1, 0, 0]);
        assert_eq!(pcm.author(&mut output_result), Ok(2));
        assert!(pcm.blank());
        assert!(
            pcm.load_data(
                &second_item,
                ChunkSpeech {
                    samples: 1,
                    completed_record: true,
                },
            )
            .is_ok()
        );
        assert_eq!(pcm.author(&mut output_result), Ok(1));
        assert!(pcm.finished_job());
        assert_eq!(
            &output_result.received_items[..output_result.quantity],
            &[0.25, 0.5, 0.75]
        );
    }

    struct OutputWithErrorInitial {
        calls: usize,
        received_items: [f32; 4],
        quantity: usize,
    }

    impl AudioOutput for OutputWithErrorInitial {
        type Error = ();

        fn author(&mut self, samples: &[f32]) -> Result<usize, Self::Error> {
            if self.calls == 0 {
                self.calls += 1;
                return Err(());
            }
            self.calls += 1;
            self.received_items[self.quantity..self.quantity + samples.len()]
                .copy_from_slice(samples);
            self.quantity += samples.len();
            Ok(samples.len())
        }

        fn cut_off(&mut self) -> Result<(), Self::Error> {
            Ok(())
        }
    }

    #[test]
    fn output_failure_preserves_cursor_and_retries_same_pending_item() {
        let mut pcm = PcmPending::new();
        let source_object = [0.25, 0.5, 0.75];
        assert!(
            pcm.load_data(
                &source_object,
                ChunkSpeech {
                    samples: 3,
                    completed_record: true,
                },
            )
            .is_ok()
        );
        let mut output_result = OutputWithErrorInitial {
            calls: 0,
            received_items: [0.0; 4],
            quantity: 0,
        };
        assert_eq!(
            pcm.author(&mut output_result),
            Err(FailureWriting::Output(()))
        );
        assert_eq!(pcm.remaining(), &source_object);
        assert_eq!(pcm.author(&mut output_result), Ok(3));
        assert!(pcm.finished_job());
        assert_eq!(
            &output_result.received_items[..output_result.quantity],
            &source_object
        );
    }

    #[test]
    fn discards_suffix_after_partial_acceptance_and_loads_only_new_generation() {
        let mut pcm = PcmPending::new();
        let previous = [0.25, 0.5, 0.75];
        let new_instance = [0.9, 1.0];
        assert!(
            pcm.load_data(
                &previous,
                ChunkSpeech {
                    samples: 3,
                    completed_record: false,
                },
            )
            .is_ok()
        );
        let mut output_result = OutputFalse::new([1, 2, 0, 0]);
        assert_eq!(pcm.author(&mut output_result), Ok(1));
        assert_eq!(pcm.remaining(), &[0.5, 0.75]);
        assert_eq!(pcm.discard_item(), 2);
        assert!(pcm.blank());
        assert!(!pcm.finished_job());
        assert!(
            pcm.load_data(
                &new_instance,
                ChunkSpeech {
                    samples: 2,
                    completed_record: false,
                },
            )
            .is_ok()
        );
        assert_eq!(pcm.author(&mut output_result), Ok(2));
        assert_eq!(
            &output_result.received_items[..output_result.quantity],
            &[0.25, 0.9, 1.0]
        );
    }

    #[test]
    fn discard_opens_state_even_after_pending_chunk_has_finished() {
        let mut pcm = PcmPending::new();
        let previous = [0.25, 0.5];
        let new_instance = [0.75];
        assert!(
            pcm.load_data(
                &previous,
                ChunkSpeech {
                    samples: 2,
                    completed_record: true,
                },
            )
            .is_ok()
        );
        assert_eq!(pcm.discard_item(), 2);
        assert!(!pcm.finished_job());
        assert!(
            pcm.load_data(
                &new_instance,
                ChunkSpeech {
                    samples: 1,
                    completed_record: false,
                },
            )
            .is_ok()
        );
        let mut output_result = OutputFalse::new([1, 0, 0, 0]);
        assert_eq!(pcm.author(&mut output_result), Ok(1));
        assert_eq!(
            &output_result.received_items[..output_result.quantity],
            &[0.75]
        );
        assert!(!pcm.finished_job());
    }

    // The last chunk was taken whole, so nothing is left to discard but its end.
    #[test]
    fn a_finished_pcm_starts_again_after_a_discard() {
        let chunk = |samples, completed_record| ChunkSpeech {
            samples,
            completed_record,
        };
        let mut pcm = PcmPending::new();
        assert!(pcm.load_data(&[0.25, 0.5], chunk(2, true)).is_ok());
        let mut output_result = OutputFalse::new([2, 1, 0, 0]);
        assert_eq!(pcm.author(&mut output_result), Ok(2));
        assert!(pcm.finished_job());
        assert!(pcm.load_data(&[0.75], chunk(1, false)).is_err());
        assert_eq!(pcm.discard_item(), 0);
        assert!(!pcm.finished_job());
        assert!(pcm.load_data(&[0.75], chunk(1, false)).is_ok());
        assert_eq!(pcm.author(&mut output_result), Ok(1));
        assert_eq!(
            &output_result.received_items[..output_result.quantity],
            &[0.25, 0.5, 0.75]
        );
        assert!(!pcm.finished_job());
    }

    struct ControlTest {
        fails: bool,
        attempts: Cell<u8>,
    }

    impl ControlTest {
        const fn new(fails: bool) -> Self {
            Self {
                fails,
                attempts: Cell::new(0),
            }
        }
    }

    impl CutoffImmediate for ControlTest {
        type Error = ();
        fn cut_off(&self) -> Result<(), ()> {
            self.attempts.set(self.attempts.get() + 1);
            if self.fails { Err(()) } else { Ok(()) }
        }
    }

    #[test]
    fn any_control_failure_clears_pcm_and_tries_both() {
        let whole = ChunkSpeech {
            samples: 2,
            completed_record: true,
        };
        for (fails_speech, fails_audio) in
            [(false, false), (true, false), (false, true), (true, true)]
        {
            let mut pcm = PcmPending::new();
            assert!(pcm.load_data(&[0.25, 0.5], whole).is_ok());
            let (voice, audio) = (
                ControlTest::new(fails_speech),
                ControlTest::new(fails_audio),
            );
            let outcome = cut_and_clear(&mut pcm, &voice, &audio);
            let failed = outcome.as_ref().err();
            let failed = failed.map(|error| (error.voice.is_some(), error.audio.is_some()));
            let expected = (fails_speech || fails_audio).then_some((fails_speech, fails_audio));
            assert_eq!(failed, expected);
            assert_eq!(outcome.ok(), expected.is_none().then_some(2));
            assert_eq!((voice.attempts.get(), audio.attempts.get()), (1, 1));
            assert!(pcm.blank() && !pcm.finished_job());
        }
    }
}
