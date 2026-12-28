//! The "first frame delivered" and "first frame audible" marks, which the audio callback writes.
//!
//! - Delivered: the time when the callback copies to the graph buffer the first samples of the new
//!   phrase, whether silence or not.
//! - Audible: the time when the first nonzero sample of that phrase comes out: the callback's time
//!   plus the sample's position within the block, at the voice's frequency. The zeros espeak puts
//!   at the start of the synthesis lie between the two marks.
//!
//! Two ends that share an [`AvisoCuadro`]:
//!
//! - The loop arms it with the phrase's cause as soon as the order entered the voice engine, and
//!   disarms it at each cut.
//! - The callback ([`MarcaCuadro`]) looks at the armed causes before processing; if after
//!   processing it copied current samples, it takes each matching cause and writes its mark with
//!   its own writer.
//!
//! Order invariant: the loop cuts (advances the audio generation with an `AcqRel` operation) and
//! only then arms the cause with `Release`. The callback reads the cause with `Acquire` before
//! calling the processor. Whoever sees the cause armed also sees the new generation, and the
//! processor only copies samples of the current generation: every sample copied after seeing the
//! cause belongs to the new phrase or a later one, never to the cut voice. A cause that the
//! callback had already read and that the loop disarms afterwards writes nothing, because the
//! taking is a `compare_exchange` of that same cause to zero. Each mark has its own slot and is
//! taken separately: the delivered one may have been written in one callback and the audible one in
//! a later one.
//!
//! The callback does not reserve, takes no locks and writes no logs: two atomic reads, the
//! monotonic time (`clock_gettime` via vdso) and, once per phrase and per mark, a
//! `compare_exchange` and the send to the mark ring, which discards and counts if it is full. The
//! time is taken after processing: the sample offset is measured from the start of the block, so
//! the audible mark runs ahead of the real time by what the processor took (microseconds).

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Instant;

use application_layer::RecordLatency;

use super::registration::RecordInRing;

use super::stages::Stage;
use super::text_stages::StageText;

/// Nanoseconds per second, to convert a sample offset to time.
const NANOS_PER_SECOND: u64 = 1_000_000_000;

/// The causes whose first frame is awaited; zero means "none".
#[derive(Default)]
pub struct NoticeFrame {
    delivered: AtomicU32,
    audible: AtomicU32,
}

/// The causes the callback read before processing.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Anticipated {
    delivered: u32,
    audible: u32,
}

impl NoticeFrame {
    /// The loop has already sent this cause's phrase (after cutting). A null cause arms nothing.
    pub fn assemble(&self, cause: u32) {
        self.delivered.store(cause, Ordering::Release);
        self.audible.store(cause, Ordering::Release);
    }

    /// The loop cut or there is nothing to wait for.
    pub fn disarm(&self) {
        self.delivered.store(0, Ordering::Release);
        self.audible.store(0, Ordering::Release);
    }

    /// The phrase of this cause will not sound, so it waits for nothing.
    pub fn forget(&self, cause: u32) {
        for checkbox in [&self.delivered, &self.audible] {
            Self::record(checkbox, cause);
        }
    }

    /// Another phrase takes the voice: only what waits for this cause may still sound.
    pub fn keep_only(&self, cause: u32) {
        for checkbox in [&self.delivered, &self.audible] {
            let waiting = checkbox.load(Ordering::Acquire);
            if waiting != cause {
                // If the callback was first, it already took the mark.
                Self::record(checkbox, waiting);
            }
        }
    }

    #[cfg(test)]
    pub(super) fn is_waiting_for(&self, cause: u32) -> bool {
        let waiting = self.expected_items();
        waiting.delivered == cause && waiting.audible == cause
    }

    /// The causes waiting for their first frame, or zero.
    fn expected_items(&self) -> Anticipated {
        Anticipated {
            delivered: self.delivered.load(Ordering::Acquire),
            audible: self.audible.load(Ordering::Acquire),
        }
    }

    /// `true` only once per cause and slot: whoever achieves it writes the mark.
    fn record(checkbox: &AtomicU32, cause: u32) -> bool {
        checkbox
            .compare_exchange(cause, 0, Ordering::AcqRel, Ordering::Relaxed)
            .is_ok()
    }
}

/// What the audio processor reported for a callback.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Copied {
    /// muestras vigentes copiadas a la salida.
    pub samples: usize,
    /// Place, within the output, of the first nonzero copied sample.
    pub first_no_null: Option<usize>,
}

/// The callback end: writes the marks of the stages [`Etapa::PrimerCuadroEntregado`] and
/// [`Etapa::PrimerCuadroAudible`], and the first-audible-frame mark of the character echo and of
/// the cursor text.
pub struct MarkFrame {
    notice: Arc<NoticeFrame>,
    /// The echo notice: the cause of the character awaiting its first audible frame.
    notice_echo: Arc<NoticeFrame>,
    /// The text notice: the cause of the cursor text awaiting its first audible frame.
    notice_text: Arc<NoticeFrame>,
    output_writer: RecordInRing,
    base: Instant,
    /// Voice frequency, in samples per second; with zero the offset is not added.
    frequency: u32,
}

impl MarkFrame {
    /// `escritor` is for the callback's exclusive use; `base` is the same zero hour as the loop's
    /// marker.
    #[must_use]
    pub const fn new_instance(
        notice: Arc<NoticeFrame>,
        notice_echo: Arc<NoticeFrame>,
        notice_text: Arc<NoticeFrame>,
        output_writer: RecordInRing,
        base: Instant,
    ) -> Self {
        Self {
            notice,
            notice_echo,
            notice_text,
            output_writer,
            base,
            frequency: 0,
        }
    }

    /// The voice frequency, used to convert the sample's position within the block to time.
    #[must_use]
    pub const fn with_frequency(mut self, frequency: u32) -> Self {
        self.frequency = frequency;
        self
    }

    /// The causes awaited before processing; they are passed to [`MarcaCuadro::copiado`]
    /// afterwards.
    #[must_use]
    pub fn expected_items(&self) -> Anticipated {
        self.notice.expected_items()
    }

    /// The echo cause awaiting its first audible frame, if there is one.
    #[must_use]
    pub fn expected_echo(&self) -> Anticipated {
        self.notice_echo.expected_items()
    }

    /// The cursor-text cause awaiting its first audible frame, if there is one.
    #[must_use]
    pub fn expected_text(&self) -> Anticipated {
        self.notice_text.expected_items()
    }

    /// After processing: for each awaited cause, once, writes the delivered mark if current samples
    /// were copied and the audible one if any came out nonzero.
    pub fn copied_value(
        &mut self,
        expected_items: Anticipated,
        expected_echo: Anticipated,
        expected_text: Anticipated,
        copied_value: Copied,
    ) {
        if copied_value.samples == 0 {
            return;
        }
        self.mark_copied(expected_items, copied_value);
        self.copied_echo(expected_echo, copied_value);
        self.copied_text(expected_text, copied_value);
    }

    /// Writes the first-frame marks of the armed causes, of the focus and of the echo.
    fn mark_copied(&mut self, expected_items: Anticipated, copied_value: Copied) {
        if expected_items.delivered == 0 && expected_items.audible == 0 {
            return;
        }
        let hour = u64::try_from(self.base.elapsed().as_nanos()).unwrap_or(u64::MAX);
        if expected_items.delivered != 0
            && NoticeFrame::record(&self.notice.delivered, expected_items.delivered)
        {
            self.output_writer.stamp(
                Stage::FirstFrameDelivered.number(),
                expected_items.delivered,
                hour,
            );
        }
        if let Some(place) = copied_value.first_no_null
            && expected_items.audible != 0
            && NoticeFrame::record(&self.notice.audible, expected_items.audible)
        {
            let hour = hour.saturating_add(self.displacement_ns(place));
            self.output_writer.stamp(
                Stage::FirstFrameAudible.number(),
                expected_items.audible,
                hour,
            );
        }
    }

    /// Writes the character echo marks: only the first-audible-frame one.
    pub fn copied_echo(&mut self, expected_items: Anticipated, copied_value: Copied) {
        let Some(place) = copied_value.first_no_null else {
            return;
        };
        if copied_value.samples == 0
            || expected_items.audible == 0
            || !NoticeFrame::record(&self.notice_echo.audible, expected_items.audible)
        {
            return;
        }
        let hour = u64::try_from(self.base.elapsed().as_nanos()).unwrap_or(u64::MAX)
            + self.displacement_ns(place);
        self.output_writer.stamp(
            super::echo_stages::StageEcho::FirstFrameAudible.number(),
            expected_items.audible,
            hour,
        );
    }

    /// Writes the cursor text mark: only the first-audible-frame one.
    pub fn copied_text(&mut self, expected_items: Anticipated, copied_value: Copied) {
        let Some(place) = copied_value.first_no_null else {
            return;
        };
        if copied_value.samples == 0
            || expected_items.audible == 0
            || !NoticeFrame::record(&self.notice_text.audible, expected_items.audible)
        {
            return;
        }
        let hour = u64::try_from(self.base.elapsed().as_nanos()).unwrap_or(u64::MAX)
            + self.displacement_ns(place);
        self.output_writer.stamp(
            StageText::FirstFrameAudible.number(),
            expected_items.audible,
            hour,
        );
    }

    /// The time it takes for the sample that is `lugar` samples after the start to sound.
    fn displacement_ns(&self, place: usize) -> u64 {
        if self.frequency == 0 {
            return 0;
        }
        let place = u64::try_from(place).unwrap_or(u64::MAX);
        place.saturating_mul(NANOS_PER_SECOND) / u64::from(self.frequency)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::*;
    use concurrency::{ReaderMarks, create_marks};

    fn mount() -> (Arc<NoticeFrame>, MarkFrame, ReaderMarks) {
        let notice = Arc::new(NoticeFrame::default());
        let (output_writer, screen_reader) = create_marks(8).unwrap();
        let output_writer = RecordInRing::new_item(output_writer);
        let mark = MarkFrame::new_instance(
            Arc::clone(&notice),
            Arc::default(),
            Arc::default(),
            output_writer,
            Instant::now(),
        );
        (notice, mark, screen_reader)
    }

    fn with_audio(samples: usize, first_no_null: Option<usize>) -> Copied {
        Copied {
            samples,
            first_no_null,
        }
    }

    fn stages(screen_reader: &mut ReaderMarks) -> Vec<(u8, u32)> {
        screen_reader
            .pending_items()
            .map(|m| (m.stage, m.cause))
            .collect()
    }

    #[test]
    fn marks_once_per_cause_and_only_with_samples() {
        let (notice, mut mark, mut screen_reader) = mount();
        mark.copied_value(
            mark.expected_items(),
            Anticipated::default(),
            Anticipated::default(),
            with_audio(10, Some(0)),
        );
        assert_eq!(screen_reader.pending_items().count(), 0);
        notice.assemble(3);
        let cause = mark.expected_items();
        mark.copied_value(
            cause,
            Anticipated::default(),
            Anticipated::default(),
            with_audio(0, None),
        );
        assert_eq!(screen_reader.pending_items().count(), 0);
        mark.copied_value(
            cause,
            Anticipated::default(),
            Anticipated::default(),
            with_audio(64, Some(0)),
        );
        mark.copied_value(
            cause,
            Anticipated::default(),
            Anticipated::default(),
            with_audio(64, Some(0)),
        );
        assert_eq!(
            stages(&mut screen_reader),
            [
                (Stage::FirstFrameDelivered.number(), 3),
                (Stage::FirstFrameAudible.number(), 3)
            ]
        );
        assert_eq!(mark.expected_items(), Anticipated::default());
    }

    #[test]
    fn silence_is_delivered_but_inaudible_until_first_nonzero_sample() {
        let (notice, mut mark, mut screen_reader) = mount();
        notice.assemble(1);
        mark.copied_value(
            mark.expected_items(),
            Anticipated::default(),
            Anticipated::default(),
            with_audio(64, None),
        );
        assert_eq!(
            stages(&mut screen_reader),
            [(Stage::FirstFrameDelivered.number(), 1)]
        );
        mark.copied_value(
            mark.expected_items(),
            Anticipated::default(),
            Anticipated::default(),
            with_audio(64, None),
        );
        assert_eq!(screen_reader.pending_items().count(), 0);
        mark.copied_value(
            mark.expected_items(),
            Anticipated::default(),
            Anticipated::default(),
            with_audio(64, Some(10)),
        );
        assert_eq!(
            stages(&mut screen_reader),
            [(Stage::FirstFrameAudible.number(), 1)]
        );
    }

    #[test]
    fn audible_time_adds_sample_position_to_voice_frequency() {
        let (notice, mark, mut screen_reader) = mount();
        let mut mark = mark.with_frequency(22_050);
        notice.assemble(1);
        mark.copied_value(
            mark.expected_items(),
            Anticipated::default(),
            Anticipated::default(),
            with_audio(470, Some(441)),
        );
        let marks: Vec<_> = screen_reader.pending_items().collect();
        assert_eq!(marks.len(), 2);
        // 441 muestras a 22.050 Hz son exactamente 20 ms.
        assert_eq!(marks[1].nanos - marks[0].nanos, 20_000_000);
    }

    #[test]
    fn disarmed_cause_does_not_mark_after_read() {
        let (notice, mut mark, mut screen_reader) = mount();
        notice.assemble(1);
        let cause = mark.expected_items();
        notice.disarm();
        mark.copied_value(
            cause,
            Anticipated::default(),
            Anticipated::default(),
            with_audio(64, Some(0)),
        );
        assert_eq!(screen_reader.pending_items().count(), 0);
    }

    // The sound of a phrase is never the one of another that was cut before it could sound.
    #[test]
    fn a_cancelled_phrase_gets_no_credit_for_the_next_sound() {
        let (notice, mut mark, mut screen_reader) = mount();
        let echo = Arc::clone(&mark.notice_echo);
        echo.assemble(5);
        notice.assemble(6);
        assert_eq!(mark.expected_echo().audible, 5);
        // the phrase of the second one takes the voice before anything sounds
        for waiting in [&echo, &notice] {
            waiting.keep_only(6);
        }
        mark.copied_value(
            mark.expected_items(),
            mark.expected_echo(),
            mark.expected_text(),
            with_audio(64, Some(0)),
        );
        assert_eq!(
            stages(&mut screen_reader),
            [
                (Stage::FirstFrameDelivered.number(), 6),
                (Stage::FirstFrameAudible.number(), 6)
            ]
        );
    }

    #[test]
    fn new_cause_replaces_previous_cause() {
        let (notice, mut mark, mut screen_reader) = mount();
        notice.assemble(1);
        let old_item = mark.expected_items();
        notice.assemble(2);
        mark.copied_value(
            old_item,
            Anticipated::default(),
            Anticipated::default(),
            with_audio(64, Some(0)),
        );
        assert_eq!(screen_reader.pending_items().count(), 0);
        mark.copied_value(
            mark.expected_items(),
            Anticipated::default(),
            Anticipated::default(),
            with_audio(64, Some(0)),
        );
        let causes: Vec<u32> = screen_reader.pending_items().map(|m| m.cause).collect();
        assert_eq!(causes, [2, 2]);
    }
}
