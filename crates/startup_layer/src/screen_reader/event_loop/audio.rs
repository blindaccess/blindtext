//! the count of the first pcm written: the first audio write after an order closes the measurement
//! of that cause. the rounds in which the audio ring accepted nothing are counted and attributed to
//! the cause in progress.

use application_layer::awaited_sound::VoiceEvent;

use super::super::continuation_stages::StageContinuation;
use super::super::speech_output::{EventOrderSpeech, Progress};
use super::super::stages::Stage;
use super::super::voice_stages::StageSpeech;
use super::ReaderLoop;

impl ReaderLoop {
    /// Follows what the voice did in a pass, and marks the first sound of each order.
    pub(super) fn note_first_pcm(&mut self, advance: Progress) {
        if advance.blocked_item {
            self.counters.writes_blocked += 1;
            self.awaited.note_voice(VoiceEvent::NoRoom);
        }
        match advance.order {
            Some(EventOrderSpeech::Failure(id)) => {
                let cause = self.voice.cause_of_order(id);
                self.awaited.note_voice(VoiceEvent::Failed { cause });
            }
            Some(EventOrderSpeech::Start(order)) => {
                self.awaited.note_voice(VoiceEvent::Started { order });
            }
            _ => {}
        }
        if !advance.wrote_value {
            return;
        }
        let written = self.awaited.take_written();
        if let Some(cause) = written.first {
            self.indicator.stamp(Stage::FirstPcmWritten, cause);
        }
        self.counters.first_pcm_after_wait_of_place += u32::from(written.lacked_room);
        if let Some(cause) = written.continuation {
            self.note_pcm_continuation(cause);
        }
    }

    /// the current samples ahead of the callback, according to the audio producer.
    fn depth(&self) -> u64 {
        self.voice.depth()
    }

    // Marks the first PCM of the continuation.
    fn note_pcm_continuation(&mut self, cause: u32) {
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
                    let nanos = self.indicator.nanos_of(hour);
                    self.indicator.mark_number_in(stage.number(), cause, nanos);
                }
            }
        }
    }
}
