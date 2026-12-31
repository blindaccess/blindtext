//! The mixer as the processor of a `PipeWire` stream.

use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use ffi_pipewire::ProcessAudio;

use super::ProcessorMix;

impl<const N: usize> ProcessAudio for ProcessorMix<N> {
    fn execute_processing(&mut self, output_result: &mut [f32]) {
        let _summary = self.process_callback(output_result);
    }

    fn channels(&self) -> u8 {
        if self.stereo { 2 } else { 1 }
    }

    fn maximum_frames(&self) -> usize {
        ProcessorMix::maximum_frames(self)
    }

    fn counter_errors_callback(&self) -> Option<Arc<AtomicU64>> {
        Some(Arc::clone(&self.errors_callback))
    }
}
