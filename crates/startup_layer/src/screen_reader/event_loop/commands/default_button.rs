//! Reads the default button of the focus window.

use std::error::Error;

use domain::{Role, State};
use infrastructure_atspi::mirror::ViewObject;
use infrastructure_atspi::mirror::table::option_flags;
use messages::command_notice::CommandNotice;
use messages::speak_focus::write_focus;
use messages::window_title::write_no_default_button;

use super::super::ReaderLoop;
use super::status_bar::inside;
use super::window_title::window_in_mirror;

// Tell whether an object is the default button, or a button of which nobody knows it now.
fn may_be_default(view: &ViewObject<'_>) -> bool {
    view.states.includes(State::Defaulted)
        || view.role == Role::ControlButton && view.obsolete(option_flags::OBSOLETE_STATES)
}

impl ReaderLoop {
    /// says the button that is activated with Enter in the focus window (f20.004).
    pub(super) fn say_default_button(&mut self) -> Result<(), Box<dyn Error>> {
        let cause = self.origin_state.of_source(self.indicator.now_ns());
        let mirror = self.live.service_ref().mirror();
        let Some(window) = window_in_mirror(mirror, self.bus.as_str(), self.file_path.as_str())
        else {
            return self.say_command_notice(CommandNotice::Unavailable);
        };
        let candidates = mirror
            .objects_of(window.application_layer)
            .filter(|view| may_be_default(view) && !view.defunct())
            .filter(|view| inside(mirror, view, window.id));
        let mut is_unsure = false;
        let button = { candidates }.find(|view| {
            let is_old = view.obsolete(option_flags::OBSOLETE_STATES | option_flags::OBSOLETE_ROLE);
            is_unsure |= is_old;
            !is_old
        });
        // the one from before may no longer be the default one
        if button.is_none() && is_unsure {
            return self.say_command_notice(CommandNotice::Unavailable);
        }
        self.phrase.clear();
        let language = self.voice.language();
        // the fixed buffer never returns an error
        let _ = match button {
            Some(button) => {
                let name = button.as_domain().object_name;
                write_focus(&mut self.phrase, name, button.role, language)
            }
            None => write_no_default_button(&mut self.phrase, language),
        };
        self.say_response_command(cause)
    }
}
