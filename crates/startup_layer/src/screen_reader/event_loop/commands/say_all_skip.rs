//! Go forward and back during a continuous reading (f20.010).

use std::collections::VecDeque;
use std::error::Error;
use std::time::{Duration, Instant};

use domain::{ClassAnnouncement, TraversalStream};
use messages::command_notice::CommandNotice;

use super::super::ReaderLoop;
use super::super::reading_place::ReadingPlace;
use super::super::relations::Destination;
use super::super::source_items::unsaid::Scope;
use super::{FirstPart, SayAll};

/// How long a reading that a key has cut waits for the order to go forward or back.
const RESUME_WINDOW: Duration = Duration::from_secs(3);

/// How long the last part of a text may sound after its end has been found.
const LAST_PART_WINDOW: Duration = Duration::from_secs(30);

const SOUNDED_OBJECTS: usize = 16;

/// Pieces of a long sentence to which the reading can go back.
const SOUNDED_PIECES: usize = 64;

// The place of the last part that sounded in each object, with the newest at the end.
pub(in super::super) struct SoundedParts {
    objects: VecDeque<(Destination, i32)>,
    /// Where the pieces of a long sentence start, up to the part that sounds, which is one of them
    /// or comes right after them.
    pieces: VecDeque<i32>,
    inside_sentence: bool,
}

impl SoundedParts {
    // Start where the reading starts, before anything sounds.
    pub(in super::super) fn starting(object: &Destination, start: i32) -> Self {
        let mut objects = VecDeque::with_capacity(SOUNDED_OBJECTS);
        objects.push_back((*object, start));
        Self {
            objects,
            pieces: VecDeque::new(),
            inside_sentence: false,
        }
    }

    // Keep one place for each object, and those of the pieces of the last long sentence.
    pub(in super::super) fn note(&mut self, object: &Destination, start: i32, is_piece: bool) {
        let was_piece = std::mem::replace(&mut self.inside_sentence, is_piece);
        let previous = match self.objects.back_mut() {
            Some((last, place)) if last == object => Some(std::mem::replace(place, start)),
            _ => {
                if self.objects.len() == SOUNDED_OBJECTS {
                    self.objects.pop_front();
                }
                self.objects.push_back((*object, start));
                None
            }
        };
        match previous.filter(|_| is_piece || was_piece) {
            Some(previous) if previous < start => {
                if self.pieces.len() == SOUNDED_PIECES {
                    self.pieces.pop_front();
                }
                self.pieces.push_back(previous);
            }
            // The same piece sounds again.
            Some(_) => {}
            None => self.pieces.clear(),
        }
    }

    // Give the part before the one that sounds, and whether it is a piece of the same sentence.
    fn step_back(&mut self) -> Option<(Destination, i32, bool)> {
        let (_, start) = self.objects.back_mut()?;
        let piece = self.pieces.pop_back();
        self.inside_sentence = piece.is_some();
        if let Some(piece) = piece {
            *start = piece;
        } else if *start > 0 {
            // One place before the part that sounds belongs to the part before it.
            *start -= 1;
        } else if self.objects.len() > 1 {
            // The part opens its object, so return to the last part of the one before.
            self.objects.pop_back();
        }
        let (object, start) = self.objects.back().copied()?;
        Some((object, start, piece.is_some()))
    }
}

// A reading that was cut, with the start of the part that followed.
pub(in super::super) struct PausedSayAll {
    say: SayAll,
    place: ReadingPlace,
    next_start: i32,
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
        let next_start = if say.waiting_order.is_some() || say.refused.take().is_some() {
            say.rest = say.asked_rest;
            self.spoken_text.request.range_extent().0
        } else {
            say.following
        };
        self.commands.paused = Some(PausedSayAll {
            place: self.place_of_reading(&say),
            say,
            next_start,
            at: Instant::now(),
            ended: false,
        });
    }

    // The page and the window of the text that is being read.
    fn place_of_reading(&self, say: &SayAll) -> ReadingPlace {
        let mirror = self.live.service_ref().mirror();
        let source = say.traversal.current_item().reference();
        let object = mirror.id_de(source.sender, source.file_path);
        object.map_or_else(ReadingPlace::default, |object| {
            ReadingPlace::of_text(mirror, object)
        })
    }

    // Tell whether the focus is still in the application, the page and the window of a reading.
    fn stays_with(&self, paused: &PausedSayAll) -> bool {
        let mirror = self.live.service_ref().mirror();
        let source = paused.say.traversal.current_item().reference();
        source.sender == self.bus.as_str()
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
                next_start: say.following,
                say,
                at: Instant::now(),
                ended: true,
            });
        }
        self.cut_say_all();
    }

    // Say why the reading that the user asked for has ended before anything of it was said, or in
    // the middle.
    pub(super) fn explain_unheard_reading(&mut self) -> Result<(), Box<dyn Error>> {
        if self.commands.say_all.is_some() || self.commands.first_part == FirstPart::NotAwaited {
            return Ok(());
        }
        let was = std::mem::replace(&mut self.commands.first_part, FirstPart::NotAwaited);
        if was == FirstPart::Broken {
            // it waits for the end of what is being said
            let notice = CommandNotice::BrokenReading.text(self.voice.language());
            let scope = Scope::of_application(self.bus.as_str());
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
    pub(in super::super) fn skip_say_all(&mut self, forward: bool) -> Result<(), Box<dyn Error>> {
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
        say.waiting_order = None;
        say.following = paused.next_start;
        if !forward && let Some((object, start, is_piece)) = say.sounded.step_back() {
            if *say.traversal.current_item() != object {
                say.traversal = TraversalStream::new_item(object);
            }
            say.following = start;
            say.rest = say.sentence_end.filter(|_| is_piece);
        }
        self.cancel_text_cursor();
        self.commands.say_all = Some(say);
        self.commands.first_part = FirstPart::Awaited;
        // The end of the text left the reading in lines.
        self.restore_reading_granularity();
        self.request_line_say_all();
    }
}

#[cfg(test)]
mod tests {
    use infrastructure_atspi::input_event::ReferenceObject;

    use super::{Destination, SOUNDED_OBJECTS, SoundedParts};

    // Name a paragraph of a document.
    fn paragraph(number: usize) -> Destination {
        Destination::desde(ReferenceObject {
            sender: ":1.7",
            file_path: &format!("/paragraph/{number}"),
        })
        .unwrap()
    }

    // Going back crosses the start of a paragraph to the last part of the one before.
    #[test]
    fn going_back_crosses_the_start_of_an_object() {
        let mut parts = SoundedParts::starting(&paragraph(1), 12);
        parts.note(&paragraph(1), 0, false);
        parts.note(&paragraph(1), 30, false);
        parts.note(&paragraph(2), 0, false);
        assert!(parts.step_back() == Some((paragraph(1), 30, false)));
        assert!(parts.step_back() == Some((paragraph(1), 29, false)));
        parts.note(&paragraph(1), 0, false);
        assert!(parts.step_back() == Some((paragraph(1), 0, false)));
    }

    // A long sentence goes back piece by piece, and then to the sentence before it.
    #[test]
    fn going_back_follows_the_pieces_of_a_long_sentence() {
        let mut parts = SoundedParts::starting(&paragraph(1), 0);
        parts.note(&paragraph(1), 0, false);
        for (start, is_piece) in [(20, false), (4_000, true), (8_000, true)] {
            parts.note(&paragraph(1), start, is_piece);
        }
        assert!(parts.step_back() == Some((paragraph(1), 4_000, true)));
        // the piece sounds again, and the reading goes on
        parts.note(&paragraph(1), 4_000, true);
        parts.note(&paragraph(1), 8_000, true);
        assert!(parts.step_back() == Some((paragraph(1), 4_000, true)));
        assert!(parts.step_back() == Some((paragraph(1), 20, true)));
        assert!(parts.step_back() == Some((paragraph(1), 19, false)));
    }

    // The sentence after a long one goes back to its last piece, and the next one does not.
    #[test]
    fn going_back_enters_a_long_sentence_by_its_end() {
        let mut parts = SoundedParts::starting(&paragraph(1), 0);
        for (start, is_piece) in [(20, false), (4_000, true), (8_000, true), (8_600, false)] {
            parts.note(&paragraph(1), start, is_piece);
        }
        assert!(parts.step_back() == Some((paragraph(1), 8_000, true)));
        parts.note(&paragraph(1), 8_000, true);
        parts.note(&paragraph(1), 8_600, false);
        parts.note(&paragraph(1), 8_620, false);
        assert!(parts.step_back() == Some((paragraph(1), 8_619, false)));
        parts.note(&paragraph(2), 0, false);
        assert!(parts.step_back() == Some((paragraph(1), 8_619, false)));
    }

    // A long reading keeps its most recent objects.
    #[test]
    fn a_long_reading_keeps_its_recent_objects() {
        let mut parts = SoundedParts::starting(&paragraph(0), 0);
        for number in 1..=SOUNDED_OBJECTS + 5 {
            parts.note(&paragraph(number), 0, false);
        }
        assert_eq!(parts.objects.len(), SOUNDED_OBJECTS);
        assert!(parts.step_back() == Some((paragraph(SOUNDED_OBJECTS + 4), 0, false)));
    }
}
