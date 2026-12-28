//! The detailed «where am I»: the basics plus the window and its status bar.

use std::error::Error;
use std::time::{Duration, Instant};

use domain::ReaderCommand;
use messages::window_title::{DetailHeading, write_detail_heading};

use super::super::ReaderLoop;
use super::status_bar::{status_bar_of, write_bar};
use super::window_title::window_in_mirror;
use messages::command_notice::CommandNotice;

/// two presses of «where am I» closer together than this request the detailed one.
pub(super) const DOUBLE_PRESS: Duration = Duration::from_millis(500);

impl ReaderLoop {
    /// the commands that read the focus window: title, bar, button and detailed where am I.
    pub(super) fn execute_window_command(
        &mut self,
        reader_command: ReaderCommand,
    ) -> Result<(), Box<dyn Error>> {
        match reader_command {
            ReaderCommand::WhereIAmDetailed => self.say_where_i_am_detailed(),
            ReaderCommand::ReadTheTitle => self.say_window_title(),
            ReaderCommand::ReadTheBarOfState => self.say_status_bar(),
            ReaderCommand::ReadTheButtonPerDefault => self.say_default_button(),
            ReaderCommand::ReadTheLinkCurrent => self.say_link_destination(),
            ReaderCommand::ReadTheSelectionCurrent => self.say_selection_current(),
            ReaderCommand::SaySizeANDPosition => self.say_size_position(),
            ReaderCommand::SayAllForward | ReaderCommand::SayAllBackward => {
                self.skip_say_all(matches!(reader_command, ReaderCommand::SayAllForward))
            }
            _ => self.execute_system_command(reader_command),
        }
    }

    /// collects the replies of the commands that wait on the bus: title, link and selection.
    pub(in super::super) fn advance_window_commands(&mut self) -> Result<(), Box<dyn Error>> {
        self.explain_unheard_reading()?;
        self.advance_window_title()?;
        self.advance_link_destination()?;
        self.advance_selection_current()?;
        self.advance_actions()?;
        self.advance_object_navigation()?;
        self.advance_object_activation()?;
        self.advance_table_navigation()?;
        self.advance_size_position()
    }

    // A new key leaves without effect the answers that are on their way.
    pub(in super::super) fn cancel_answers(&mut self) {
        let service = self.live.service();
        self.commands.window_title.cancel(service);
        self.commands.link.cancel(service);
        self.commands.selection.cancel(service);
        self.commands.extents.cancel(service);
        self.commands.actions.note_key(service);
    }

    /// the second consecutive press of «where am I» requests the detailed one (f20.001).
    pub(super) fn say_where_i_am_pressed(&mut self) -> Result<(), Box<dyn Error>> {
        let now = Instant::now();
        let previous = self.commands.last_where_i_am.replace(now);
        if previous.is_some_and(|previous| now.duration_since(previous) < DOUBLE_PRESS) {
            self.commands.last_where_i_am = None;
            return self.say_where_i_am_detailed();
        }
        self.say_where_i_am()
    }

    /// says the full focus, its window's title, and the status bar, if there is one.
    pub(super) fn say_where_i_am_detailed(&mut self) -> Result<(), Box<dyn Error>> {
        if !self.assemble_where_i_am() {
            return self.say_command_notice(CommandNotice::NoFocus);
        }
        let mirror = self.live.service_ref().mirror();
        let language = self.voice.language();
        if let Some(window) = window_in_mirror(mirror, self.bus.as_str(), self.file_path.as_str()) {
            // the fixed buffer never returns an error
            let title = window.as_domain().object_name;
            if let Some(title) = title.filter(|title| !title.trim().is_empty()) {
                let _ = write_detail_heading(&mut self.phrase, DetailHeading::Window, language);
                let _ = std::fmt::Write::write_str(&mut self.phrase, title);
            }
            if let Some(bar) = status_bar_of(mirror, &window) {
                let _ = write_detail_heading(&mut self.phrase, DetailHeading::StatusBar, language);
                let _ = write_bar(&mut self.phrase, mirror, &bar, language);
            }
        }
        self.commands.cause = self.origin_state.of_source(self.indicator.now_ns());
        self.say_response_command(self.commands.cause)?;
        self.add_line_of_paragraph();
        Ok(())
    }
}
