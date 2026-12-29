//! What the user has not started to hear of the last orders of the voice.
//!
//! The voice takes an order long before its first sound. This piece follows which cause waits for it, so
//! that each sound is measured for its own order.

use std::time::Instant;

/// Something that the voice tells of its orders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceEvent {
    /// There was sound, and no room for it.
    NoRoom,
    /// The order of this cause makes no sound.
    Failed { cause: u32 },
    /// The sound of this order comes next.
    Started { order: u64 },
}

/// The causes whose first sound has just been written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WrittenSound {
    pub first: Option<u32>,
    /// The first sound had to wait for room.
    pub lacked_room: bool,
    pub continuation: Option<u32>,
}

/// The orders whose first sound has not been written.
#[derive(Clone, Copy, Debug)]
pub struct AwaitedSound {
    first: Option<u32>,
    lacked_room: bool,
    /// The cause of a continuation and its order.
    continuation: Option<(u32, u64)>,
    is_continuation_next: bool,
    last_order: Instant,
}

impl AwaitedSound {
    /// Starts with nothing ordered.
    #[must_use]
    pub const fn starting(now: Instant) -> Self {
        Self {
            first: None,
            lacked_room: false,
            continuation: None,
            is_continuation_next: false,
            last_order: now,
        }
    }

    /// A new focus leaves what was awaited, and counts as an order.
    pub const fn restart(&mut self, now: Instant) {
        *self = Self::starting(now);
    }

    /// When the voice took the last order.
    #[must_use]
    pub const fn last_order(&self) -> Instant {
        self.last_order
    }

    /// Notes that the voice took an order.
    pub const fn note_order(&mut self, now: Instant) {
        self.last_order = now;
    }

    /// The cause whose first sound is awaited.
    #[must_use]
    pub const fn first(&self) -> Option<u32> {
        self.first
    }

    /// Waits for the first sound of a cause.
    pub const fn await_first(&mut self, cause: u32) {
        self.first = Some(cause);
    }

    /// Goes on waiting for an earlier cause, if there was one: the first sound still belongs to it.
    pub fn keep_first(&mut self, earlier: Option<u32>) {
        self.first = earlier.or(self.first);
    }

    /// Waits for the first sound of a continuation.
    pub const fn await_continuation(&mut self, cause: u32, order: u64) {
        self.continuation = Some((cause, order));
        self.is_continuation_next = false;
    }

    /// Follows the voice.
    pub fn note_voice(&mut self, event: VoiceEvent) {
        match event {
            VoiceEvent::NoRoom => self.lacked_room |= self.first.is_some(),
            // what sounds next is not the first sound of a phrase that failed
            VoiceEvent::Failed { cause } => {
                self.first.take_if(|first| *first == cause);
            }
            // the first part may start after the second one was ordered
            VoiceEvent::Started { order } => {
                self.is_continuation_next |= self.continuation.is_some_and(|(_, own)| own == order);
            }
        }
    }

    /// Some sound was written: tells of which causes it is the first one.
    pub fn take_written(&mut self) -> WrittenSound {
        let first = self.first.take();
        let continuation = std::mem::take(&mut self.is_continuation_next)
            .then(|| self.continuation.take())
            .flatten();
        WrittenSound {
            first,
            lacked_room: first.is_some() && std::mem::take(&mut self.lacked_room),
            continuation: continuation.map(|(cause, _)| cause),
        }
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    const NOTHING: WrittenSound = WrittenSound {
        first: None,
        lacked_room: false,
        continuation: None,
    };

    // The name of a focus is ordered, and its details behind it.
    #[test]
    fn each_sound_belongs_to_its_order() {
        let mut awaited = AwaitedSound::starting(Instant::now());
        awaited.await_first(5);
        awaited.await_continuation(5, 21);
        awaited.note_voice(VoiceEvent::Started { order: 20 });
        awaited.note_voice(VoiceEvent::NoRoom);
        let first = WrittenSound {
            first: Some(5),
            lacked_room: true,
            continuation: None,
        };
        assert_eq!(awaited.take_written(), first);
        assert_eq!(awaited.take_written(), NOTHING);
        awaited.note_voice(VoiceEvent::Started { order: 21 });
        let second = WrittenSound {
            continuation: Some(5),
            ..NOTHING
        };
        assert_eq!(awaited.take_written(), second);
        assert_eq!(awaited.take_written(), NOTHING);
    }

    // A phrase that failed has no first sound, and the next one keeps its own.
    #[test]
    fn a_phrase_that_failed_is_not_awaited() {
        let mut awaited = AwaitedSound::starting(Instant::now());
        awaited.await_first(5);
        awaited.note_voice(VoiceEvent::Failed { cause: 4 });
        assert_eq!(awaited.first(), Some(5));
        awaited.note_voice(VoiceEvent::Failed { cause: 5 });
        assert_eq!(awaited.take_written(), NOTHING);
    }

    // What is added to a focus does not take its first sound, unless it had already sounded.
    #[test]
    fn an_addition_keeps_the_first_sound_of_its_focus() {
        for (earlier, expected) in [(Some(5), 5), (None, 6)] {
            let mut awaited = AwaitedSound::starting(Instant::now());
            awaited.await_first(6);
            awaited.keep_first(earlier);
            assert_eq!(awaited.first(), Some(expected));
        }
    }

    // Another focus cuts the one before, whose sound will not come.
    #[test]
    fn a_new_focus_starts_clean() {
        let start = Instant::now();
        let mut awaited = AwaitedSound::starting(start);
        awaited.await_first(5);
        awaited.await_continuation(5, 21);
        awaited.note_voice(VoiceEvent::Started { order: 21 });
        let later = start + std::time::Duration::from_secs(1);
        awaited.restart(later);
        assert_eq!(awaited.take_written(), NOTHING);
        assert_eq!(awaited.last_order(), later);
    }
}
