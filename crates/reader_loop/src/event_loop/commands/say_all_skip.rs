//! Go forward and back during a continuous reading (f20.010).

use crate::LoopError;
use std::time::{Duration, Instant};

use domain::ClassAnnouncement;
use messages::command_notice::CommandNotice;

use super::super::ReaderLoop;
use super::{FirstPart, SayAll};
use application_layer::{queries::AskedText, reading_place::ReadingPlace, waiting_speech::Scope};

/// How long a reading that a key has cut waits for the order to go forward or back.
const RESUME_WINDOW: Duration = Duration::from_secs(3);

/// How long the last part of a text may sound after its end has been found.
const LAST_PART_WINDOW: Duration = Duration::from_secs(30);

// A reading that was cut. It goes on from the part that followed.
pub(in super::super) struct PausedSayAll {
    say: SayAll,
    place: ReadingPlace,
    at: Instant,
    ended: bool,
}

impl ReaderLoop {
    // Keep the reading before a key cuts it. The part in the queue has not sounded yet.
    pub(in super::super) fn pause_say_all(&mut self) {
        let Some(mut say) = self.commands.say_all.take() else {
            self.pause_last_part();
            return;
        };
        // what had no room has not sounded either
        if say.waiting_order.take().is_some() | say.refused.take().is_some() {
            say.course
                .give_up(self.cursor_text.request.range_extent().0);
        }
        self.commands.paused = Some(PausedSayAll {
            place: self.place_of_reading(&say),
            say,
            at: Instant::now(),
            ended: false,
        });
    }

    // The page and the window of the text that is being read.
    fn place_of_reading(&self, say: &SayAll) -> ReadingPlace {
        let mirror = self.desk.live.service_ref().mirror();
        let source = say.course.object().as_reference();
        let object = mirror.id_of(source.sender, source.path);
        object.map_or_else(ReadingPlace::default, |object| {
            ReadingPlace::of_text(mirror, object)
        })
    }

    // Tell whether the focus is still in the application, the page and the window of a reading.
    fn stays_with(&self, paused: &PausedSayAll) -> bool {
        let mirror = self.desk.live.service_ref().mirror();
        let source = paused.say.course.object().as_reference();
        source.sender == self.desk.bus.as_str()
            && !self
                .focus_current()
                .is_some_and(|focus| paused.place.differs(ReadingPlace::of_text(mirror, focus)))
    }

    // The first key after the end of a text may still go back from its last part.
    fn pause_last_part(&mut self) {
        if let Some(paused) = self.commands.paused.as_mut()
            && std::mem::take(&mut paused.ended)
            && paused.at.elapsed() < LAST_PART_WINDOW
        {
            paused.at = Instant::now();
        }
    }

    // Keep a reading that reached the end of the text while its last part sounds.
    pub(in super::super) fn end_say_all(&mut self) {
        if let Some(say) = self.commands.say_all.take() {
            self.commands.paused = Some(PausedSayAll {
                place: self.place_of_reading(&say),
                say,
                at: Instant::now(),
                ended: true,
            });
        }
        self.cut_say_all();
    }

    // Say why the reading that the user asked for has ended before anything of it was said, or in
    // the middle.
    pub(super) fn explain_unheard_reading(&mut self) -> Result<(), LoopError> {
        if self.commands.say_all.is_some() || self.commands.first_part == FirstPart::NotAwaited {
            return Ok(());
        }
        let was = std::mem::replace(&mut self.commands.first_part, FirstPart::NotAwaited);
        if was == FirstPart::Broken {
            // it waits for the end of what is being said
            let notice = CommandNotice::BrokenReading.text(self.desk.language);
            let scope = Scope::of_application(self.desk.bus.as_str());
            self.speak_in(scope, notice, ClassAnnouncement::AnnouncementPolite)?;
            return Ok(());
        }
        let ended = self.commands.paused.as_ref().is_some_and(|say| say.ended);
        self.say_command_notice(if ended {
            CommandNotice::NoMoreText
        } else {
            CommandNotice::Unavailable
        })
    }

    // Go on from the next part or return to the one before.
    pub(in super::super) fn skip_say_all(&mut self, forward: bool) -> Result<(), LoopError> {
        let paused = self.commands.paused.take();
        let resumes =
            |paused: &PausedSayAll| paused.at.elapsed() <= RESUME_WINDOW && self.stays_with(paused);
        let Some(paused) = paused.filter(resumes) else {
            return self.say_command_notice(CommandNotice::NoReading);
        };
        self.read_on(paused, forward);
        Ok(())
    }

    // Go on after a pause, however long it was, while the reading is in the same place.
    pub(super) fn resume_say_all(&mut self) {
        let paused = self.commands.paused.take();
        if let Some(paused) = paused.filter(|paused| self.stays_with(paused)) {
            self.read_on(paused, true);
        }
    }

    // Read again from the part that waited, or from the one before.
    fn read_on(&mut self, paused: PausedSayAll, forward: bool) {
        let mut say = paused.say;
        if !forward {
            say.course.go_back();
        }
        self.cancel_text_cursor();
        self.commands.say_all = Some(say);
        self.commands.first_part = FirstPart::Awaited;
        // The end of the text left the reading in lines.
        self.restore_reading_granularity();
        self.request_line_say_all();
    }
}
