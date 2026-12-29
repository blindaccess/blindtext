//! Reads the title of the focus window and delivers the replies of the commands to the voice.

use std::error::Error;
use std::fmt::Write as _;
use std::time::Instant;

use domain::{ClassAnnouncement, Role, TextFixed, say_if_cut};
use infrastructure_atspi::input_event::ReferenceObject;
use infrastructure_atspi::mirror::{Mirror, ViewObject, table::option_flags};
use infrastructure_atspi::navigation_target::HEIGHT_MAXIMUM;
use infrastructure_atspi::service::{RelatedNameState, RequestNameRelated, ServiceMirror};
use infrastructure_speech::ErrorEngineSpeech;
use messages::command_notice::CommandNotice;
use messages::screen_reader::sentence_cut;
use messages::window_title::write_window_title;

use super::super::ReaderLoop;
use super::super::relations::Destination;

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
    focus: Option<Destination>,
    window: Destination,
    /// The last window that had been activated.
    foreground: Option<Destination>,
}

impl AskedTitle {
    // The title still answers the window of the focus or, if nobody knows it, the same focus.
    fn is_current(
        &self,
        focus: Option<&Destination>,
        window: Option<&Destination>,
        foreground: Option<&Destination>,
    ) -> bool {
        let is_same = window.map_or(self.focus.as_ref() == focus, |window| {
            *window == self.window
        });
        is_same && self.foreground.as_ref() == foreground
    }
}

impl TitleRequest {
    pub(in super::super) fn new_item() -> Self {
        Self {
            request: RequestNameRelated::new_item(),
            asked: None,
            response: TextFixed::new_item(),
            cause: None,
        }
    }

    // Leave the question without an answer.
    pub(super) fn cancel(&mut self, service: &mut ServiceMirror) {
        if self.cause.take().is_some() {
            service.cancel_name_related(&mut self.request);
        }
    }
}

/// the window, dialog or frame nearest the focus, if the mirror knows it.
pub(super) fn window_in_mirror<'a>(
    mirror: &'a Mirror,
    bus: &str,
    file_path: &str,
) -> Option<ViewObject<'a>> {
    let mut current = mirror.id_de(bus, file_path)?;
    for _ in 0..HEIGHT_MAXIMUM {
        let view = mirror.accessible_object(current)?;
        if view.obsolete(option_flags::OBSOLETE_ROLE) {
            return None;
        }
        if matches!(
            view.role,
            Role::Pane | Role::Dialog | Role::WindowOfApplication | Role::Alert
        ) {
            return Some(view);
        }
        current = view.as_domain().parent_node?;
    }
    None
}

impl ReaderLoop {
    /// says the title of the window or dialog that contains the focus (f20.003).
    pub(super) fn say_window_title(&mut self) -> Result<(), Box<dyn Error>> {
        let cause = self.origin_state.of_source(self.indicator.now_ns());
        let mirror = self.live.service_ref().mirror();
        let known = window_in_mirror(mirror, self.bus.as_str(), self.file_path.as_str());
        if let Some(window) = known.filter(|view| !view.obsolete(option_flags::OBSOLETE_NAME)) {
            self.phrase.clear();
            // the fixed buffer never returns an error
            let _ = write_window_title(&mut self.phrase, window.object_name, self.voice.language());
            return self.say_response_command(cause);
        }
        // a window that the mirror does not hold, or whose name changed: the application tells it
        let Some(window) = self.window_of_focus() else {
            return self.say_command_notice(CommandNotice::NoFocus);
        };
        let asked = AskedTitle {
            focus: self.focus_destination(),
            window,
            foreground: self.window_in_front(),
        };
        let title = &mut self.commands.window_title;
        let source = window.reference();
        if self
            .live
            .service()
            .start_name_related(&mut title.request, source.sender, source.file_path)
            .is_err()
        {
            return self.say_command_notice(CommandNotice::Unavailable);
        }
        title.asked = Some(asked);
        title.cause = Some(cause);
        Ok(())
    }

    // The window of the focus that the mirror knows or, without it, the last one that was activated.
    fn window_of_focus(&self) -> Option<Destination> {
        let mirror = self.live.service_ref().mirror();
        window_in_mirror(mirror, self.bus.as_str(), self.file_path.as_str())
            .and_then(|view| mirror.reference(view.id))
            .map_or_else(
                || {
                    self.window_in_front()
                        .filter(|window| window.reference().sender == self.bus.as_str())
                },
                |(sender, file_path)| Destination::desde(ReferenceObject { sender, file_path }),
            )
    }

    // Leave the question about the title of a window when the user leaves that window.
    pub(in super::super) fn leave_title_of_window(&mut self) {
        let title = &mut self.commands.window_title;
        let Some(asked) = title.asked.as_ref().filter(|_| title.cause.is_some()) else {
            return;
        };
        let is_left = self.verification_batch.displayable().any(|(event, _)| {
            event.class_kind == "Window"
                && matches!(
                    event.value_type,
                    "Deactivate" | "Minimize" | "Close" | "Destroy"
                )
                && event.accessible_object == asked.window.reference()
        });
        if is_left {
            title.cancel(self.live.service());
        }
    }

    // The last window that was activated.
    fn window_in_front(&self) -> Option<Destination> {
        let window = self.windows_for_preheat.foreground.as_ref()?;
        Destination::desde(ReferenceObject {
            sender: window.bus(),
            file_path: window.file_path(),
        })
    }

    /// collects the name requested from the bus without blocking and says it when it arrives.
    pub(super) fn advance_window_title(&mut self) -> Result<(), Box<dyn Error>> {
        let Some(cause) = self.commands.window_title.cause else {
            return Ok(());
        };
        let (focus, window) = (self.focus_destination(), self.window_of_focus());
        let foreground = self.window_in_front();
        let asked = self.commands.window_title.asked.as_ref();
        if !asked.is_some_and(|asked| {
            asked.is_current(focus.as_ref(), window.as_ref(), foreground.as_ref())
        }) {
            self.commands.window_title.cancel(self.live.service());
            return Ok(());
        }
        let title = &mut self.commands.window_title;
        let state = self
            .live
            .service()
            .advance_name_related(&mut title.request, &mut title.response);
        let language = self.voice.language();
        let answer = match state {
            Ok(RelatedNameState::InProgress) => return Ok(()),
            // what was cut may have only blanks, and that is not a window without a title
            Ok(RelatedNameState::Completed)
                if title.response.trimmed() && title.response.as_str().trim().is_empty() =>
            {
                None
            }
            Ok(RelatedNameState::Completed) => {
                say_if_cut(&mut title.response, sentence_cut(language));
                Some(title.response.as_str())
            }
            Ok(RelatedNameState::Unsuccessful) | Err(_) => None,
        };
        title.cause = None;
        self.phrase.clear();
        // the fixed buffer never returns an error
        let _ = match answer {
            Some(answer) => write_window_title(&mut self.phrase, Some(answer), language),
            None => self
                .phrase
                .write_str(CommandNotice::Unavailable.text(language)),
        };
        self.say_response_command(cause)
    }

    // Answer a key that has nothing to read.
    pub(in super::super) fn say_command_notice(
        &mut self,
        notice: CommandNotice,
    ) -> Result<(), Box<dyn Error>> {
        let cause = self.origin_state.of_source(self.indicator.now_ns());
        self.phrase.clear();
        let _ = self.phrase.write_str(notice.text(self.voice.language()));
        self.say_response_command(cause)
    }

    pub(in super::super) fn say_response_command(
        &mut self,
        cause: u32,
    ) -> Result<(), Box<dyn Error>> {
        self.voice.cut_off()?;
        self.say_after_cut(cause)
    }

    // Send the assembled answer once the caller has cut the voice.
    pub(in super::super) fn say_after_cut(&mut self, cause: u32) -> Result<(), Box<dyn Error>> {
        // this answer takes the place of the one that still waited
        self.announcement.refused = None;
        let mark = self.voice.mark_of_now();
        self.voice.assign_cause(cause);
        match super::super::super::speech_output::announce(
            &mut self.voice,
            self.phrase.as_str(),
            ClassAnnouncement::WhereIAm,
        ) {
            Ok(()) => {
                self.journal.note(cause, self.phrase.as_str());
                self.last_order = Instant::now();
            }
            Err(ErrorEngineSpeech::QueueFull) => {
                self.counters.rejections_queue += 1;
                self.keep_refused_answer(cause, None, mark);
            }
            Err(ErrorEngineSpeech::TextLong | ErrorEngineSpeech::TextWithNul) => {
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

    fn window(file_path: &str) -> Destination {
        let sender = ":1.7";
        Destination::desde(ReferenceObject { sender, file_path }).unwrap()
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
