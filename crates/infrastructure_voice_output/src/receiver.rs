//! The `PipeWire` callback receiver: the audio processor plus its counters and the
//! first-delivered-frame and first-audible-frame marks.
//!
//! Counts how many samples left the ring toward the `PipeWire` buffer. It is the proof that the
//! written audio reached the callback; it says nothing about what happens later in the graph. The
//! counters are atomic and the mark uses its own ring: the callback does not block or reserve. If
//! the loop was waiting for room in the ring, the processor wakes it (`process_and_notify`).

use std::sync::Arc;
use std::time::Instant;

use application_layer::{
    RecordLatency,
    marks::{Copied, MarkFrame, NoticeCutoff, RecordInRing, StageCutoff},
};

use concurrency::MarkGeneration;
use ffi_pipewire::ProcessAudio;
use infrastructure_audio::ProcessorAudio;

use super::audio_counters::CountersAudio;
use super::speech_output::BLOCK_AUDIO;

/// What is done each time that the output asks for sound. It must not wait nor reserve memory.
pub type EachCall = Box<dyn FnMut() + Send>;

/// Frames that the stream accepts at most in a cycle.
pub const MAXIMUM_FRAMES: usize = 4096;

/// The mark of the first frame that no longer delivers the cut phrase. The callback writes it in
/// its own ring and its cause is that of the cut the input thread announced.
pub struct CutoffFrame {
    pub notice: Arc<NoticeCutoff>,
    pub output_writer: RecordInRing,
    pub base: Instant,
    /// When the generation changed last, while nobody knows which cut did it.
    pub changed_ns: Option<u64>,
}

impl CutoffFrame {
    /// Marks the cut whose generation this call has reached. Its notice may come a little after the
    /// change. Does not reserve.
    fn follow(&mut self, has_changed: bool, generation: Option<MarkGeneration>) {
        if has_changed {
            let nanos = u64::try_from(self.base.elapsed().as_nanos()).unwrap_or(u64::MAX);
            self.changed_ns = Some(nanos);
        }
        let (Some(nanos), Some(generation)) = (self.changed_ns, generation) else {
            return;
        };
        let Some(cause) = self.notice.reached_by(generation) else {
            return;
        };
        self.notice.settle(cause);
        self.changed_ns = None;
        self.output_writer
            .stamp(StageCutoff::FirstFrameAfterCutoff.number(), cause, nanos);
    }
}

/// The audio processor with its counters and the first-frame marks.
pub struct ReceiverAudio {
    processor: ProcessorAudio<BLOCK_AUDIO>,
    /// Mono samples of this callback; the flow is interleaved stereo and they are split between the
    /// two channels. Fixed buffer: the callback does not reserve.
    mono: [f32; MAXIMUM_FRAMES],
    counters: Arc<CountersAudio>,
    frame_state: MarkFrame,
    /// The previous callback copied current samples.
    previous_with_data: bool,
    /// The first-frame mark after a per-key cut, if there is an input thread.
    cutoff: Option<CutoffFrame>,
    each_call: Option<EachCall>,
}

impl ReceiverAudio {
    /// Wraps the processor and also returns the counters, to read them from outside the callback.
    #[must_use]
    pub fn new(
        processor: ProcessorAudio<BLOCK_AUDIO>,
        frame_state: MarkFrame,
        cutoff: Option<CutoffFrame>,
    ) -> (Self, Arc<CountersAudio>) {
        let counters = Arc::new(CountersAudio::new());
        let receiver = Self {
            processor,
            mono: [0.0; MAXIMUM_FRAMES],
            counters: Arc::clone(&counters),
            frame_state,
            previous_with_data: false,
            cutoff,
            each_call: None,
        };
        (receiver, counters)
    }

    /// Does something each time that the output asks for sound.
    #[must_use]
    pub fn with_each_call(mut self, each_call: Option<EachCall>) -> Self {
        self.each_call = each_call;
        self
    }
}

impl ProcessAudio for ReceiverAudio {
    /// Two channels: the flow declares FL and FR and each mono sample goes to both.
    fn channels(&self) -> u8 {
        2
    }

    fn is_cut(&self) -> bool {
        self.processor.is_cut()
    }

    fn execute_processing(&mut self, output_result: &mut [f32]) {
        // The frames are half the samples; what does not fit in the buffer is discarded here.
        let pictures = (output_result.len() / 2).min(MAXIMUM_FRAMES);
        let Self {
            processor,
            counters,
            frame_state,
            previous_with_data,
            cutoff,
            mono,
            each_call,
        } = self;
        if let Some(each_call) = each_call {
            each_call();
        }
        let expected_items = frame_state.expected_items();
        let expected_echo = frame_state.expected_echo();
        let expected_text = frame_state.expected_text();
        let summary = processor.process_and_notify(&mut mono[..pictures]);
        let copied_value = Copied {
            samples: summary.copied_items,
            first_no_null: summary.first_no_null,
        };
        frame_state.copied_value(expected_items, expected_echo, expected_text, copied_value);
        if let Some(cutoff) = cutoff.as_mut() {
            cutoff.follow(summary.generation_changed, processor.generation());
        }
        counters.note(pictures, summary, *previous_with_data);
        *previous_with_data = summary.copied_items > 0;
        distribute_in_stereo(&mono[..pictures], output_result);
    }
}

/// Distributes each mono sample to the two channels of the interleaved buffer: the voice comes out
/// of the left ear and of the right (f09.001).
fn distribute_in_stereo(mono: &[f32], output_result: &mut [f32]) {
    for (item_index, demonstration) in mono.iter().enumerate() {
        if let Some(couple) = output_result.get_mut(2 * item_index..2 * item_index + 2) {
            couple[0] = *demonstration;
            couple[1] = *demonstration;
        }
    }
}

#[cfg(test)]
mod test_suite {
    use super::distribute_in_stereo;

    #[test]
    fn each_mono_sample_reaches_both_channels() {
        let mut output_result = [0.0_f32; 6];
        distribute_in_stereo(&[1.0, 2.0, 3.0], &mut output_result);
        assert_eq!(output_result, [1.0, 1.0, 2.0, 2.0, 3.0, 3.0]);
    }

    #[test]
    fn oversized_input_leaves_state_unchanged() {
        let mut output_result = [9.0_f32; 4];
        distribute_in_stereo(&[1.0, 2.0, 3.0], &mut output_result);
        assert_eq!(output_result, [1.0, 1.0, 2.0, 2.0]);
    }
}
