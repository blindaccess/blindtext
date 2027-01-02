//! Reads the title of the focus window and delivers the replies of the commands to the voice.

use crate::LoopError;
use std::fmt::Write as _;
use std::time::Instant;

use crate::applications::AppQueries;
use crate::applications::RequestNameRelated;
use accessible_mirror::{Mirror, ViewObject, navigation_target::HEIGHT_MAXIMUM, option_flags};
use application_layer::{
    SpeechRefusal,
    known_objects::status_bar::is_window_of_focus,
    queries::{EventBatch, NameQueries, Reply},
};
use domain::{ClassAnnouncement, Happening, ObjectAddress, ReferenceObject, TextFixed, say_if_cut};
use messages::command_notice::CommandNotice;
use messages::screen_reader::sentence_cut;
use messages::window_title::write_window_title;

use super::super::{ReaderLoop, desk::Answer};

/// Bytes of a title that are read. The phrase has room for them and for the notice that there is more.
const TITLE_BYTES: usize = 512;

/// the active window's name requested from the bus when the mirror does not know it.
pub(in super::super) struct TitleRequest {
    request: RequestNameRelated,
    asked: Option<AskedTitle>,
    response: TextFixed<TITLE_BYTES>,
    cause: Option<u32>,
}

/// Where the reader was when it asked for a title.
struct AskedTitle {
    focus: Option<ObjectAddress>,
    window: ObjectAddress,
    /// The last window that had been activated.
    foreground: Option<ObjectAddress>,
}

impl AskedTitle {
    // The title still answers the window of the focus or, if nobody knows it, the same focus.
    fn is_current(
        &self,
        focus: Option<&ObjectAddress>,
        window: Option<&ObjectAddress>,
        foreground: Option<&ObjectAddress>,
    ) -> bool {
        let is_same = window.map_or(self.focus.as_ref() == focus, |window| {
            *window == self.window
        });
        is_same && self.foreground.as_ref() == foreground
    }
}

impl TitleRequest {
    pub(in super::super) fn new() -> Self {
        Self {
            request: RequestNameRelated::default(),
            asked: None,
            response: TextFixed::new(),
            cause: None,
        }
    }

    // Leave the question without an answer.
    pub(super) fn cancel(&mut self, service: &mut AppQueries) {
        if self.cause.take().is_some() {
            service.cancel_name_related(&mut self.request);
        }
    }
}

/// the window, dialog or frame nearest the focus, if the mirror knows it.
pub(super) fn window_in_mirror<'a>(
    mirror: &'a Mirror,
    bus: &str,
    path: &str,
) -> Option<ViewObject<'a>> {
    let mut current = mirror.id_of(bus, path)?;
    for _ in 0..HEIGHT_MAXIMUM {
        let view = mirror.accessible_object(current)?;
        if view.obsolete(option_flags::OBSOLETE_ROLE) {
            return None;
        }
        if is_window_of_focus(view.role) {
            return Some(view);
        }
        current = view.as_domain().parent_node?;
    }
    None
}

impl ReaderLoop {
    /// says the title of the window or dialog that contains the focus (f20.003).
    pub(super) fn say_window_title(&mut self) -> Result<(), LoopError> {
        let cause = self.desk.causes.of_source(self.desk.marker.now_ns());
        let mirror = self.desk.live.service_ref().mirror();
        // the window of a focus that was left is not the one of the user
        let known = if self.window_of_focus_disabled() {
            self.window_in_front().and_then(|window| {
                let window = window.as_reference();
                let id = mirror.id_of(window.sender, window.path)?;
                mirror.accessible_object(id)
            })
        } else {
            window_in_mirror(mirror, self.desk.bus.as_str(), self.desk.path.as_str())
        };
        if let Some(window) = known.filter(|view| !view.obsolete(option_flags::OBSOLETE_NAME)) {
            self.desk.phrase.clear();
            // the fixed buffer never returns an error
            let _ = write_window_title(
                &mut self.desk.phrase,
                window.object_name,
                self.desk.language,
            );
            return self.say_response_command(cause);
        }
        // a window that the mirror does not hold, or whose name changed: the application tells it
        let Some(window) = self.window_of_focus() else {
            return self.say_command_notice(CommandNotice::NoFocus);
        };
        let asked = AskedTitle {
            focus: self.desk.focus_address(),
            window,
            foreground: self.window_in_front(),
        };
        let title = &mut self.commands.window_title;
        let source = window.as_reference();
        if self
            .desk
            .live
            .service()
            .start_name_related(&mut title.request, source.sender, source.path)
            .is_err()
        {
            return self.say_command_notice(CommandNotice::Unavailable);
        }
        title.asked = Some(asked);
        title.cause = Some(cause);
        Ok(())
    }

    // The window of the focus that the mirror knows or, without it, the last one that was activated.
    fn window_of_focus(&self) -> Option<ObjectAddress> {
        // the new one has no focus yet
        if self.window_of_focus_disabled() {
            return self.window_in_front();
        }
        let mirror = self.desk.live.service_ref().mirror();
        window_in_mirror(mirror, self.desk.bus.as_str(), self.desk.path.as_str())
            .and_then(|view| mirror.reference(view.id))
            .map_or_else(
                || {
                    self.window_in_front()
                        .filter(|window| window.as_reference().sender == self.desk.bus.as_str())
                },
                |(sender, path)| ObjectAddress::from_reference(ReferenceObject { sender, path }),
            )
    }

    // Leave the question about the title of a window when the user leaves that window.
    pub(in super::super) fn leave_title_of_window(&mut self) {
        let title = &mut self.commands.window_title;
        let Some(asked) = title.asked.as_ref().filter(|_| title.cause.is_some()) else {
            return;
        };
        let is_left = self.events.told().any(|(event, _)| {
            matches!(event.what, Happening::Window(change, _) if change.leaves())
                && event.source == asked.window.as_reference()
        });
        if is_left {
            title.cancel(self.desk.live.service());
        }
    }

    // The last window that was activated.
    fn window_in_front(&self) -> Option<ObjectAddress> {
        self.prewarm.windows.foreground().copied()
    }

    /// collects the name requested from the bus without blocking and says it when it arrives.
    pub(super) fn advance_window_title(&mut self) -> Result<(), LoopError> {
        let Some(cause) = self.commands.window_title.cause else {
            return Ok(());
        };
        let (focus, window) = (self.desk.focus_address(), self.window_of_focus());
        let foreground = self.window_in_front();
        let asked = self.commands.window_title.asked.as_ref();
        if !asked.is_some_and(|asked| {
            asked.is_current(focus.as_ref(), window.as_ref(), foreground.as_ref())
        }) {
            self.commands.window_title.cancel(self.desk.live.service());
            return Ok(());
        }
        let title = &mut self.commands.window_title;
        let state = self
            .desk
            .live
            .service()
            .advance_name_related(&mut title.request, &mut title.response);
        let language = self.desk.language;
        let answer = match state {
            Ok(Reply::Pending) => return Ok(()),
            // what was cut may have only blanks, and that is not a window without a title
            Ok(Reply::Ready(()))
                if title.response.trimmed() && title.response.as_str().trim().is_empty() =>
            {
                None
            }
            Ok(Reply::Ready(())) => {
                say_if_cut(&mut title.response, sentence_cut(language));
                Some(title.response.as_str())
            }
            Ok(Reply::Unavailable) | Err(_) => None,
        };
        title.cause = None;
        self.desk.phrase.clear();
        // the fixed buffer never returns an error
        let _ = match answer {
            Some(answer) => write_window_title(&mut self.desk.phrase, Some(answer), language),
            None => self
                .desk
                .phrase
                .write_str(CommandNotice::Unavailable.text(language)),
        };
        self.say_response_command(cause)
    }

    // Give the voice what an order has written.
    pub(in super::super) fn give(&mut self, answer: Answer) -> Result<(), LoopError> {
        match answer {
            Answer::Nothing => Ok(()),
            Answer::Phrase(cause) => self.say_response_command(cause),
            Answer::Review(response, notice) => self.say_review(response, notice),
            Answer::Late => {
                let phrase = self.desk.phrase;
                self.speak_announcement(phrase.as_str(), ClassAnnouncement::AnnouncementPolite)
            }
        }
    }

    // Answer a key that has nothing to read.
    pub(in super::super) fn say_command_notice(
        &mut self,
        notice: CommandNotice,
    ) -> Result<(), LoopError> {
        let cause = self.desk.causes.of_source(self.desk.marker.now_ns());
        self.desk.phrase.clear();
        let _ = self.desk.phrase.write_str(notice.text(self.desk.language));
        self.say_response_command(cause)
    }

    pub(in super::super) fn say_response_command(&mut self, cause: u32) -> Result<(), LoopError> {
        self.voice.cut_off()?;
        self.say_after_cut(cause)
    }

    // Send the assembled answer once the caller has cut the voice.
    pub(in super::super) fn say_after_cut(&mut self, cause: u32) -> Result<(), LoopError> {
        // this answer takes the place of the one that still waited
        self.announcement.refused = None;
        let mark = self.voice.mark_of_now();
        self.voice.assign_cause(cause);
        match self
            .voice
            .announce(self.desk.phrase.as_str(), ClassAnnouncement::WhereIAm)
        {
            Ok(()) => {
                self.journal.note(cause, self.desk.phrase.as_str());
                self.awaited.note_order(Instant::now());
            }
            Err(SpeechRefusal::NoRoom) => {
                self.counters.rejections_queue += 1;
                self.keep_refused_answer(cause, None, mark);
            }
            Err(SpeechRefusal::Unsayable) => {
                self.counters.declined_items += 1;
            }
            Err(error) => return Err(error.into()),
        }
        Ok(())
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    fn window(path: &str) -> ObjectAddress {
        let sender = ":1.7";
        ObjectAddress::from_reference(ReferenceObject { sender, path }).unwrap()
    }

    // No window has told that it is active, and the focus goes to a control of another one.
    #[test]
    fn a_title_is_not_said_in_another_window() {
        let (focus, first, second) = (window("/a/1"), window("/a"), window("/b"));
        let asked = AskedTitle {
            focus: Some(focus),
            window: first,
            foreground: None,
        };
        let other = window("/b/1");
        assert!(asked.is_current(Some(&focus), None, None));
        assert!(asked.is_current(Some(&other), Some(&first), None));
        assert!(!asked.is_current(Some(&other), Some(&second), None));
        // the control itself went to the second window
        assert!(!asked.is_current(Some(&focus), Some(&second), None));
        assert!(!asked.is_current(Some(&focus), Some(&first), Some(&second)));
    }
}
