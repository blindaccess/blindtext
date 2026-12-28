//! the count of the first pcm written: the first audio write after an order closes the measurement
//! of that cause. the rounds in which the audio ring accepted nothing are counted and attributed to
//! the cause in progress.

use super::super::continuation_stages::StageContinuation;
use super::super::speech_output::{EventOrderSpeech, Progress};
use super::super::stages::Stage;
use super::super::voice_stages::StageSpeech;
use super::ReaderLoop;

impl ReaderLoop {
    /// sets the pcm and continuation waits to zero: each new focus starts clean.
    pub(super) fn restart_waits(&mut self) {
        self.waiting_pcm = None;
        self.wait_place = false;
        self.waiting_continuation = None;
        self.continuation_per_mark = false;
    }

    pub(super) fn note_first_pcm(&mut self, advance: Progress) {
        if advance.blocked_item {
            self.counters.writes_blocked += 1;
            self.wait_place |= self.waiting_pcm.is_some();
        }
        // what sounds next is not the first sound of a phrase that failed
        if let Some(EventOrderSpeech::Failure(id)) = advance.order
            && self.waiting_pcm == Some(self.voice.cause_of_order(id))
        {
            self.waiting_pcm = None;
        }
        // the first part may start after the second one was ordered
        let awaited = self.waiting_continuation.map(|(_, order)| order);
        if matches!(advance.order, Some(EventOrderSpeech::Start(id)) if Some(id) == awaited) {
            self.continuation_per_mark = true;
        }
        if !advance.wrote_value {
            return;
        }
        if let Some(cause) = self.waiting_pcm.take() {
            self.indicator.stamp(Stage::FirstPcmWritten, cause);
            if std::mem::take(&mut self.wait_place) {
                self.counters.first_pcm_after_wait_of_place += 1;
            }
        }
        self.note_pcm_continuation();
    }

    /// the current samples ahead of the callback, according to the audio producer.
    fn depth(&self) -> u64 {
        self.voice.depth()
    }

    /// Marks the first PCM of the continuation when the voice has already delivered its new order.
    fn note_pcm_continuation(&mut self) {
        if !self.continuation_per_mark {
            return;
        }
        self.continuation_per_mark = false;
        let Some((cause, _)) = self.waiting_continuation.take() else {
            return;
        };
        self.indicator
            .mark_number(StageContinuation::FirstPcm.number(), cause);
        let depth = self.depth();
        self.counters.depth_continuation = self.counters.depth_continuation.max(depth);
    }

    /// Converts the worker's hours into marks, with the cause of the phrase that each order said
    /// (zero if none was attributed).
    pub(super) fn note_hours_speech(&mut self) {
        for hours in self.voice.hours_speech() {
            let cause = self.voice.cause_of_order(hours.order);
            for (stage, hour) in [
                (StageSpeech::Taken, hours.taken),
                (StageSpeech::FirstPcm, hours.first_pcm),
                (StageSpeech::End, hours.end_point),
            ] {
                if let Some(hour) = hour {
                    let nanos = self.indicator.nanos_de(hour);
                    self.indicator.mark_number_in(stage.number(), cause, nanos);
                }
            }
        }
    }
}
