//! The latency stages of a focus's path to the first audio, and the mark writer with its clock.
//!
//! The cause of each mark comes from the `origin_state` generator: the key or event that originated the
//! phrase, and everything it causes carries it. The time is monotonic, in nanoseconds since the
//! marker was created.

use std::time::Instant;

use super::registration::RecordInRing;
use application_layer::RecordLatency;
use messages::speak_focus::{
    STAGE_DECISION, STAGE_EVENT_FILTERED, STAGE_EVENT_RECEIVED, STAGE_FIRST_FRAME_AUDIBLE,
    STAGE_FIRST_FRAME_DELIVERED, STAGE_FIRST_PCM_WRITTEN, STAGE_FOCUS_RESOLVED,
    STAGE_ORDER_TO_SPEECH,
};

/// One stage of the focus path up to the first audio, in order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Stage {
    /// The loop took the event off the channel; it does not include the time the bus took to
    /// deliver it.
    EventReceived,
    /// The batch has already gone through the filter: it was applied to the mirror, the cancelled
    /// one was discarded and the last focus change to handle remains.
    EventFiltered,
    /// The reader decided to announce this focus: it was assigned the cause, the pending item of
    /// the previous one was cancelled and the voice was cut.
    Decision,
    /// The object's name and role are already in the phrase (the text).
    FocusResolved,
    /// The phrase is already in the voice engine's queue.
    OrderTOSpeech,
    /// The audio ring accepted the phrase's first samples; this is not what is heard.
    FirstPcmWritten,
    /// The audio callback copied the new phrase's first samples into the graph's output buffer; it
    /// is the closest to "is heard" that is measured without a real sink.
    FirstFrameDelivered,
    /// The callback copied the first nonzero sample of the new phrase; the time adds that sample's
    /// position within the block. The zeros at the start of the synthesis lie before this mark and
    /// after the previous one.
    FirstFrameAudible,
}

impl Stage {
    /// All stages, in path order.
    pub const ALL_FEMININE: [Self; 8] = [
        Self::EventReceived,
        Self::EventFiltered,
        Self::Decision,
        Self::FocusResolved,
        Self::OrderTOSpeech,
        Self::FirstPcmWritten,
        Self::FirstFrameDelivered,
        Self::FirstFrameAudible,
    ];

    /// The stage number written into the mark; it grows along the path.
    #[must_use]
    pub const fn number(self) -> u8 {
        match self {
            Self::EventReceived => 1,
            Self::EventFiltered => 2,
            Self::Decision => 3,
            Self::FocusResolved => 4,
            Self::OrderTOSpeech => 5,
            Self::FirstPcmWritten => 6,
            Self::FirstFrameDelivered => 7,
            Self::FirstFrameAudible => 8,
        }
    }

    /// the stage name in the output.
    #[must_use]
    pub const fn object_name(self) -> &'static str {
        match self {
            Self::EventReceived => STAGE_EVENT_RECEIVED,
            Self::EventFiltered => STAGE_EVENT_FILTERED,
            Self::Decision => STAGE_DECISION,
            Self::FocusResolved => STAGE_FOCUS_RESOLVED,
            Self::OrderTOSpeech => STAGE_ORDER_TO_SPEECH,
            Self::FirstPcmWritten => STAGE_FIRST_PCM_WRITTEN,
            Self::FirstFrameDelivered => STAGE_FIRST_FRAME_DELIVERED,
            Self::FirstFrameAudible => STAGE_FIRST_FRAME_AUDIBLE,
        }
    }

    /// The stage carrying that number, if it exists.
    #[must_use]
    pub fn from_number(number: u8) -> Option<Self> {
        Self::ALL_FEMININE
            .into_iter()
            .find(|stage| stage.number() == number)
    }
}

/// Writes marks with the time of its own clock. Marking neither blocks nor reserves memory.
pub struct Marker<R: RecordLatency = RecordInRing> {
    registration: R,
    base: Instant,
}

impl<R: RecordLatency> Marker<R> {
    /// `base` is the zero of all the run's times: whoever marks from another thread (the audio
    /// callback) uses the same one so the marks can be subtracted.
    #[must_use]
    pub const fn new(registration: R, base: Instant) -> Self {
        Self { registration, base }
    }

    /// Nanoseconds since the marker was created.
    #[must_use]
    pub fn now_ns(&self) -> u64 {
        u64::try_from(self.base.elapsed().as_nanos()).unwrap_or(u64::MAX)
    }

    /// Marks the stage with the current time.
    pub fn stamp(&mut self, stage: Stage, cause: u32) {
        let hour = self.now_ns();
        self.registration.stamp(stage.number(), cause, hour);
    }

    /// The nanoseconds of a monotonic time relative to the marker's zero.
    #[must_use]
    pub fn nanos_of(&self, instant: Instant) -> u64 {
        u64::try_from(instant.saturating_duration_since(self.base).as_nanos()).unwrap_or(u64::MAX)
    }

    /// Marks a stage by its number, for the stages that are not part of the focus path.
    pub fn mark_number(&mut self, stage: u8, cause: u32) {
        let hour = self.now_ns();
        self.registration.stamp(stage, cause, hour);
    }

    /// Marks a stage by its number with a time taken earlier.
    pub fn mark_number_in(&mut self, stage: u8, cause: u32, hour: u64) {
        self.registration.stamp(stage, cause, hour);
    }

    /// Marks the stage with a time taken earlier.
    pub fn mark_in(&mut self, stage: Stage, cause: u32, time_ns: u64) {
        self.registration.stamp(stage.number(), cause, time_ns);
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    #[test]
    fn stage_numbers_increase_and_can_be_recovered() {
        let numbers: Vec<u8> = Stage::ALL_FEMININE
            .iter()
            .map(|stage| stage.number())
            .collect();
        assert_eq!(numbers, [1, 2, 3, 4, 5, 6, 7, 8]);
        for stage in Stage::ALL_FEMININE {
            assert_eq!(Stage::from_number(stage.number()), Some(stage));
        }
        assert_eq!(Stage::from_number(0), None);
        assert_eq!(Stage::from_number(9), None);
    }

    #[test]
    fn names_are_distinct() {
        let mut names: Vec<&str> = Stage::ALL_FEMININE
            .iter()
            .map(|stage| stage.object_name())
            .collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), Stage::ALL_FEMININE.len());
    }
}
