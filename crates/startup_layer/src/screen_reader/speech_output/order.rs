use infrastructure_audio::MarkAudio;

/// What the voice tells about its orders, which it says in the order it received them.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::screen_reader) enum EventOrderSpeech {
    Start(u64),
    Failure(u64),
    /// The voice has nothing else to say, and its last order had no sound.
    Silence(u64),
}

/// What became of the phrase that a reading waits for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::screen_reader) enum EndOfWait {
    /// It started or had no sound, so the reading goes on.
    Finished,
    /// The voice could not say it.
    Failed,
    /// A notice took its place, so it is said again.
    LeftOut,
}

pub(in crate::screen_reader) struct OrderOfReading {
    pub(super) id: u64,
    pub(super) mark: MarkAudio,
}

/// What the voice did with a text of a continuous reading.
pub(in crate::screen_reader) enum TurnOfReading {
    Taken(OrderOfReading),
    /// There was no room for it. It is offered again while nothing cuts the voice of this mark.
    Refused(MarkAudio),
    /// The voice sleeps or cannot say it.
    Ended,
}

impl OrderOfReading {
    // A later order only sounds first if this one was left out.
    pub(in crate::screen_reader) fn end_of_wait(
        &self,
        event: EventOrderSpeech,
    ) -> Option<EndOfWait> {
        match event {
            EventOrderSpeech::Start(id) | EventOrderSpeech::Silence(id) if id > self.id => {
                Some(EndOfWait::LeftOut)
            }
            EventOrderSpeech::Start(id) | EventOrderSpeech::Silence(id) => {
                (id == self.id).then_some(EndOfWait::Finished)
            }
            EventOrderSpeech::Failure(id) => (id == self.id).then_some(EndOfWait::Failed),
        }
    }
}

#[cfg(test)]
mod test_suite {
    use super::{EndOfWait, EventOrderSpeech, OrderOfReading};
    use infrastructure_audio::create_stream_audio;

    #[test]
    fn a_later_order_that_sounds_means_that_the_line_was_left_out() {
        let (control, _, _) = create_stream_audio::<64>(2).unwrap();
        let order = OrderOfReading {
            id: 8,
            mark: control.current_item().unwrap(),
        };
        let finished = Some(EndOfWait::Finished);
        let left_out = Some(EndOfWait::LeftOut);
        for (id, sounded, failed) in [
            (7, None, None),
            (8, finished, Some(EndOfWait::Failed)),
            (9, left_out, None),
        ] {
            assert_eq!(order.end_of_wait(EventOrderSpeech::Start(id)), sounded);
            assert_eq!(order.end_of_wait(EventOrderSpeech::Silence(id)), sounded);
            assert_eq!(order.end_of_wait(EventOrderSpeech::Failure(id)), failed);
        }
    }
}
