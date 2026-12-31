//! Reads the default button of the focus window.

use accessible_mirror::{ViewObject, option_flags};
use domain::{Role, State, object_current};
use messages::command_notice::CommandNotice;
use messages::speak_focus::write_focus;
use messages::window_title::write_no_default_button;

use super::super::desk::{Answer, Desk};
use super::window_title::window_in_mirror;
use application_layer::known_objects::status_bar::inside;

// Tell whether an object is the default button, or a button of which nobody knows it now.
fn may_be_default(view: &ViewObject<'_>) -> bool {
    view.states.includes(State::Defaulted)
        || view.role == Role::ControlButton && view.obsolete(option_flags::OBSOLETE_STATES)
}

/// says the button that is activated with Enter in the focus window (f20.004).
pub(super) fn default_button(desk: &mut Desk) -> Answer {
    let cause = desk.new_cause();
    let mirror = desk.live.service_ref().mirror();
    let Some(window) = window_in_mirror(mirror, desk.bus.as_str(), desk.path.as_str()) else {
        return desk.notice(CommandNotice::Unavailable);
    };
    let candidates = mirror
        .objects_of(window.application_layer)
        .filter(|view| may_be_default(view) && !view.defunct())
        .filter(|view| inside(mirror, view, window.id));
    let mut is_unsure = false;
    let button = { candidates }.find(|view| {
        let is_old = view.obsolete(option_flags::OBSOLETE_STATES | option_flags::OBSOLETE_ROLE)
            || !object_current(view.states);
        is_unsure |= is_old;
        !is_old
    });
    // the one from before may no longer be the default one
    if button.is_none() && is_unsure {
        return desk.notice(CommandNotice::Unavailable);
    }
    desk.phrase.clear();
    let language = desk.language;
    // the fixed buffer never returns an error
    let _ = match button {
        Some(button) => {
            let name = button.as_domain().object_name;
            write_focus(&mut desk.phrase, name, button.role, language)
        }
        None => write_no_default_button(&mut desk.phrase, language),
    };
    Answer::Phrase(cause)
}
