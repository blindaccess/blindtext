//! Says the status bar of the focus window.

use crate::LoopError;
use application_layer::known_objects::status_bar::{is_in_doubt, status_bar_of, write_bar};
use messages::command_notice::CommandNotice;
use messages::window_title::write_status_bar;

use super::super::ReaderLoop;
use super::window_title::window_in_mirror;

impl ReaderLoop {
    /// says the status bar of the focus window: its name or that of its parts (f20.002).
    pub(super) fn say_status_bar(&mut self) -> Result<(), LoopError> {
        let cause = self.causes.of_source(self.marker.now_ns());
        let mirror = self.live.service_ref().mirror();
        let window = window_in_mirror(mirror, self.bus.as_str(), self.path.as_str());
        let Some(window) = window else {
            return self.say_command_notice(CommandNotice::Unavailable);
        };
        let bar = status_bar_of(mirror, &window);
        if bar.is_some_and(|bar| is_in_doubt(mirror, &bar)) {
            return self.say_command_notice(CommandNotice::Unavailable);
        }
        self.phrase.clear();
        let language = self.language;
        // the fixed buffer never returns an error
        let _ = match bar {
            Some(bar) => write_bar(&mut self.phrase, mirror, &bar, language),
            None => write_status_bar(&mut self.phrase, std::iter::empty(), language),
        };
        self.say_response_command(cause)
    }
}
