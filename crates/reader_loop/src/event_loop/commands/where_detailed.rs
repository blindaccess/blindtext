//! The detailed «where am I»: the basics plus the window and its status bar.

use crate::LoopError;
use std::time::{Duration, Instant};

use domain::ReaderCommand;
use messages::window_title::{DetailHeading, write_detail_heading};

use super::super::ReaderLoop;
use super::window_title::window_in_mirror;
use super::{default_button, status_bar};
use application_layer::known_objects::status_bar::{status_bar_of, write_known_bar};
use messages::command_notice::CommandNotice;

/// two presses of «where am I» closer together than this request the detailed one.
pub(super) const DOUBLE_PRESS: Duration = Duration::from_millis(500);

impl ReaderLoop {
    /// the commands that read the focus window: title, bar, button and detailed where am I.
    pub(super) fn execute_window_command(
        &mut self,
        reader_command: ReaderCommand,
    ) -> Result<(), LoopError> {
        match reader_command {
            ReaderCommand::WhereIAmDetailed => self.say_where_i_am_detailed(),
            ReaderCommand::ReadTheTitle => self.say_window_title(),
            ReaderCommand::ReadTheBarOfState => {
                let answer = status_bar::status_bar(&mut self.desk);
                self.give(answer)
            }
            ReaderCommand::ReadTheButtonPerDefault => {
                let answer = default_button::default_button(&mut self.desk);
                self.give(answer)
            }
            ReaderCommand::ReadTheLinkCurrent => {
                let is_lost = self.has_lost_focus();
                let answer = self.commands.link.ask(&mut self.desk, is_lost);
                self.give(answer)
            }
            ReaderCommand::ReadTheSelectionCurrent => {
                let (focus, readable) = (self.focus_current(), self.focus_for_selection());
                let selection = &mut self.commands.selection;
                let answer = selection.ask(&mut self.desk, focus, readable);
                self.give(answer)
            }
            ReaderCommand::SaySizeANDPosition => {
                let answer = self.commands.extents.ask(&mut self.desk);
                self.give(answer)
            }
            ReaderCommand::SayAllForward | ReaderCommand::SayAllBackward => {
                self.skip_say_all(matches!(reader_command, ReaderCommand::SayAllForward))
            }
            _ => self.execute_system_command(reader_command),
        }
    }

    /// collects the replies of the commands that wait on the bus: title, link and selection.
    pub(in super::super) fn advance_window_commands(&mut self) -> Result<(), LoopError> {
        self.explain_unheard_reading()?;
        self.advance_window_title()?;
        let is_lost = self.has_lost_focus();
        let answer = self.commands.link.advance(&mut self.desk, is_lost);
        self.give(answer)?;
        self.advance_asked_selection()?;
        let generation = self.details.turns.current_cause();
        let answer = self.commands.actions.advance(&mut self.desk, generation);
        self.give(answer)?;
        self.advance_navigator()?;
        let answer = self.commands.extents.advance(&mut self.desk);
        self.give(answer)
    }

    // Go on with the selection that the user asked, while it can be read.
    fn advance_asked_selection(&mut self) -> Result<(), LoopError> {
        if !self.commands.selection.is_asked() {
            return Ok(());
        }
        let (focus, readable) = (self.focus_current(), self.focus_for_selection());
        let selection = &mut self.commands.selection;
        let answer = selection.advance(&mut self.desk, focus, readable);
        self.give(answer)
    }

    // Go on with the move, the activation or the table that the user asked.
    fn advance_navigator(&mut self) -> Result<(), LoopError> {
        if !self.commands.navigation.is_busy() {
            return Ok(());
        }
        let focus = self.focus_current();
        let answer = self.commands.navigation.advance(&mut self.desk, focus);
        self.give(answer)
    }

    // A new key leaves without effect the answers that are on their way.
    pub(in super::super) fn cancel_answers(&mut self) {
        let service = self.desk.live.service();
        self.commands.window_title.cancel(service);
        self.commands.link.cancel(service);
        self.commands.selection.cancel(service);
        self.commands.extents.cancel(service);
        self.commands.actions.note_key(service);
    }

    /// the second consecutive press of «where am I» requests the detailed one (f20.001).
    pub(super) fn say_where_i_am_pressed(&mut self) -> Result<(), LoopError> {
        let now = Instant::now();
        let previous = self.commands.last_where_i_am.replace(now);
        if previous.is_some_and(|previous| now.duration_since(previous) < DOUBLE_PRESS) {
            self.commands.last_where_i_am = None;
            return self.say_where_i_am_detailed();
        }
        self.say_where_i_am()
    }

    /// says the full focus, its window's title, and the status bar, if there is one.
    pub(super) fn say_where_i_am_detailed(&mut self) -> Result<(), LoopError> {
        if !self.assemble_where_i_am() {
            return self.say_command_notice(CommandNotice::NoFocus);
        }
        let mirror = self.desk.live.service_ref().mirror();
        let language = self.desk.language;
        if let Some(window) =
            window_in_mirror(mirror, self.desk.bus.as_str(), self.desk.path.as_str())
        {
            // the fixed buffer never returns an error
            let title = window.as_domain().object_name;
            if let Some(title) = title.filter(|title| !title.trim().is_empty()) {
                let _ =
                    write_detail_heading(&mut self.desk.phrase, DetailHeading::Window, language);
                let _ = std::fmt::Write::write_str(&mut self.desk.phrase, title);
            }
            if let Some(bar) = status_bar_of(mirror, &window) {
                let _ =
                    write_detail_heading(&mut self.desk.phrase, DetailHeading::StatusBar, language);
                let _ = write_known_bar(&mut self.desk.phrase, mirror, &bar, language);
            }
        }
        self.commands.cause = self.desk.causes.of_source(self.desk.marker.now_ns());
        self.say_response_command(self.commands.cause)?;
        self.add_line_of_paragraph();
        Ok(())
    }
}
