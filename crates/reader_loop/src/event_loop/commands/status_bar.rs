//! Says the status bar of the focus window.

use application_layer::known_objects::status_bar::{is_in_doubt, status_bar_of, write_bar};
use messages::command_notice::CommandNotice;
use messages::window_title::write_status_bar;

use super::super::desk::{Answer, Desk};
use super::window_title::window_in_mirror;

/// says the status bar of the focus window: its name or that of its parts (f20.002).
pub(super) fn status_bar(desk: &mut Desk) -> Answer {
    let cause = desk.new_cause();
    let mirror = desk.live.service_ref().mirror();
    let window = window_in_mirror(mirror, desk.bus.as_str(), desk.path.as_str());
    let Some(window) = window else {
        return desk.notice(CommandNotice::Unavailable);
    };
    let bar = status_bar_of(mirror, &window);
    if bar.is_some_and(|bar| is_in_doubt(mirror, &bar)) {
        return desk.notice(CommandNotice::Unavailable);
    }
    desk.phrase.clear();
    let language = desk.language;
    // the fixed buffer never returns an error
    let _ = match bar {
        Some(bar) => write_bar(&mut desk.phrase, mirror, &bar, language),
        None => write_status_bar(&mut desk.phrase, std::iter::empty(), language),
    };
    Answer::Phrase(cause)
}
