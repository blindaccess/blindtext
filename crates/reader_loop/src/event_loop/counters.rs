//! the counts the loop keeps for the run and what it delivers on close.

use super::super::journal::Log;
use super::hits::HitsMirror;
use super::wake::SamplesWake;
use crate::Live;
use application_layer::voice_port::VoiceOutput;

/// counts of what happened during the run.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Counters {
    /// focus changes handled.
    pub focuses: u32,
    /// focus changes that a later one in the same batch left unsaid.
    pub replaced: u32,
    /// foci whose first part had nothing to say.
    pub without_text: u32,
    /// second parts said right after the first.
    pub seconds_said: u32,
    /// second parts discarded because another focus arrived first.
    pub seconds_discarded: u32,
    /// current samples ahead of the callback when writing the first PCM of a continuation.
    pub depth_continuation: u64,
    /// voice blocks published and how many go out entirely as zero.
    pub blocks_speech: u64,
    pub blocks_speech_in_zero: u64,
    /// focus batches requested from the service.
    pub batches_started: u32,
    /// focus batches cancelled because another focus arrived.
    pub batches_cancelled: u32,
    /// times the speech engine returned `QueueFull` on the first attempt of a text.
    pub rejections_queue: u32,
    /// pending texts that the engine accepted when retried.
    pub retries_ok: u32,
    /// pending texts that a new focus replaced before they entered the engine.
    pub pending_replaced: u32,
    /// second parts omitted due to loop overload.
    pub discarded_overload: u32,
    /// keys that cut the voice from the input thread.
    pub cuts_key: u32,
    /// cuts the input thread could not make.
    pub cuts_failed: u32,
    /// pending texts that a key cut before they entered the engine.
    pub texts_cut: u32,
    /// cursor text requests that failed or timed out (f11.012).
    pub texts_failed: u32,
    /// the input thread could not be opened.
    pub input_failed: u32,
    /// reason the input thread ended, if it ended before closing.
    pub input_end: u32,
    /// characters spoken by the echo.
    pub echoes_said: u32,
    /// keys that produced no echo because the focus was a password.
    pub echoes_in_password: u32,
    /// texts inserted without a pending character (text that did not come from a key).
    pub echoes_without_key: u32,
    /// characters discarded because the waiting queue was full.
    pub echoes_discarded: u32,
    /// phrases the speech engine rejected without dying.
    pub declined_items: u32,
    /// bus trips needed to learn the object's name.
    pub round_trips: u32,
    /// focus batches that failed.
    pub batches_failed: u32,
    /// times the accessibility bus was lost.
    pub lost_bus: u32,
    /// times it was reconnected.
    pub reconnected_bus: u32,
    /// samples the `PipeWire` callback copied from the audio ring; the close completes it.
    pub audio_copied: u64,
    /// rounds in which the audio ring accepted nothing of what was to be written.
    pub writes_blocked: u64,
    /// phrases whose first PCM waited for room in the audio ring (what remained of the previous cut
    /// still occupied the ring until the next `PipeWire` cycle).
    pub first_pcm_after_wait_of_place: u32,
    /// idle streaks in which the loop spun before sleeping (f11.029).
    pub streaks_with_rotation: u32,
    /// spin spans of the whole run: each one is a loop pass without sleeping.
    pub segments_of_rotation: u64,
    /// focus events discarded because the bus name or the path did not fit in their buffer.
    pub cut_references: u32,
    /// focus cases whose path was measured with the reserve counter (feature `count-reservations`).
    pub focuses_measured: u32,
    /// focus events whose traversal reserved memory at least once.
    pub focuses_with_reservations: u32,
    /// maximum reservations of a single focus event.
    pub maximum_reservations_focus: u32,
    /// mirror prewarms started when a window is activated (f06.035).
    pub warmed_started: u32,
    /// mirror prewarms that finished with the complete mirror.
    pub warmed_complete: u32,
    /// prewarms cancelled because a focus event arrived.
    pub warmed_cancelled: u32,
    /// focus events that started right after a complete prewarm.
    pub focuses_after_prewarmed: u32,
    /// of those focus events, the ones announced as complete in the first phase, with no second
    /// phase.
    pub focuses_after_prewarmed_first_time: u32,
    /// focus events that started without a complete prewarm before.
    pub focuses_without_prewarmed: u32,
    /// of those focus events, the ones announced as complete in the first phase, with no second
    /// phase.
    pub focuses_without_prewarmed_first_time: u32,
    /// mirror hits by toolkit: focus resolved without bus trips (f06.037).
    pub hits: HitsMirror,
}

impl Counters {
    /// The changes of focus that came, also the ones that another one of the same batch replaced.
    #[must_use]
    pub const fn attended_focuses(&self) -> u32 {
        self.focuses.saturating_add(self.replaced)
    }
}

/// what remains of the loop at the end, to close and count it.
pub struct ShutdownEvent {
    pub live: Live,
    pub voice: Box<dyn VoiceOutput>,
    pub journal: Log,
    pub counters: Counters,
    pub wakeups: SamplesWake,
    /// The name of the reader in the session, which goes on until this is dropped.
    pub session: Option<Box<dyn application_layer::session_bus::SessionBus>>,
}
