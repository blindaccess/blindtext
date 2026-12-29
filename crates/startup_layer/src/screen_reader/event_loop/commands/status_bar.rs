//! Reads the status bar of the focus window.

use std::error::Error;

use domain::{ObjectId, Role, State};
use infrastructure_atspi::mirror::{Mirror, ViewObject, table::option_flags};
use infrastructure_atspi::navigation_target::HEIGHT_MAXIMUM;
use messages::command_notice::CommandNotice;
use messages::language::SessionLanguage;
use messages::screen_reader::sentence_cut;
use messages::window_title::{write_empty_status_bar, write_status_bar};

use super::super::ReaderLoop;
use super::window_title::window_in_mirror;

/// how many parts of the status bar are said at most.
const MAXIMUM_PARTS: usize = 16;

/// `true` if `ancestor` is among the ancestors of `view`.
pub(super) fn inside(mirror: &Mirror, view: &ViewObject<'_>, ancestor: ObjectId) -> bool {
    let mut current = view.as_domain().parent_node;
    for _ in 0..HEIGHT_MAXIMUM {
        match current {
            Some(id) if id == ancestor => return true,
            Some(id) => {
                current = mirror
                    .accessible_object(id)
                    .and_then(|view| view.as_domain().parent_node);
            }
            None => return false,
        }
    }
    false
}

/// the window's visible status bar, if the mirror knows it.
pub(super) fn status_bar_of<'a>(
    mirror: &'a Mirror,
    window: &ViewObject<'_>,
) -> Option<ViewObject<'a>> {
    mirror
        .objects_of(window.application_layer)
        .filter(|view| view.as_domain().role == Role::BarOfState && is_shown(view))
        .filter(|view| inside(mirror, view, window.id))
        // one that is surely on the screen goes before one that may be hidden
        .min_by_key(|view| view.obsolete(option_flags::OBSOLETE_STATES))
}

// Tell whether an object is not known to be hidden.
fn is_shown(view: &ViewObject<'_>) -> bool {
    !view.defunct()
        && (view.obsolete(option_flags::OBSOLETE_STATES)
            || view.states.includes(State::VisibleInScreen))
}

// Tell whether a part has something to say, or nobody knows it now.
fn has_text(view: &ViewObject<'_>) -> bool {
    view.obsolete(option_flags::OBSOLETE_NAME)
        || view.object_name.is_some_and(|name| !name.trim().is_empty())
}

/// the bar's children with a text, in screen order, and how many there are, which may be more.
fn parts_of(mirror: &Mirror, bar: &ViewObject<'_>) -> ([(u32, ObjectId); MAXIMUM_PARTS], usize) {
    let mut parts = [(0, bar.id); MAXIMUM_PARTS];
    let (mut length, mut total) = (0, 0);
    for child in mirror
        .objects_of(bar.application_layer)
        .filter(|view| view.as_domain().parent_node == Some(bar.id) && is_shown(view))
        .filter(has_text)
    {
        total += 1;
        let part = (child.index_in_parent.unwrap_or(u32::MAX), child.id);
        let place = parts[..length].partition_point(|earlier| *earlier < part);
        if place == MAXIMUM_PARTS {
            continue;
        }
        // the last one leaves its place when there are too many
        length = (length + 1).min(MAXIMUM_PARTS);
        parts[place..length].rotate_right(1);
        parts[place] = part;
    }
    (parts, total)
}

// Tell whether the name of the bar or of one of its parts is not known now.
fn renamed(mirror: &Mirror, bar: &ViewObject<'_>) -> bool {
    let (parts, total) = parts_of(mirror, bar);
    let parts = parts.iter().take(total).map(|(_, id)| *id);
    std::iter::once(bar.id)
        .chain(parts)
        .filter_map(|id| mirror.accessible_object(id))
        .any(|view| view.obsolete(option_flags::OBSOLETE_NAME))
}

/// writes the bar's name or, if it has none, that of its parts.
pub(super) fn write_bar(
    destination: &mut impl std::fmt::Write,
    mirror: &Mirror,
    bar: &ViewObject<'_>,
    language: SessionLanguage,
) -> std::fmt::Result {
    let own = bar.as_domain().object_name;
    if own.is_some_and(|name| !name.trim().is_empty()) {
        return write_status_bar(destination, own.into_iter(), language);
    }
    let (parts, total) = parts_of(mirror, bar);
    if total == 0 {
        return write_empty_status_bar(destination, language);
    }
    let names = parts
        .iter()
        .take(total)
        .filter_map(|(_, id)| mirror.accessible_object(*id))
        .filter_map(|view| view.as_domain().object_name);
    write_status_bar(destination, names, language)?;
    if total > MAXIMUM_PARTS {
        destination.write_str(sentence_cut(language))?;
    }
    Ok(())
}

impl ReaderLoop {
    /// says the status bar of the focus window: its name or that of its parts (f20.002).
    pub(super) fn say_status_bar(&mut self) -> Result<(), Box<dyn Error>> {
        let cause = self.origin_state.of_source(self.indicator.now_ns());
        let mirror = self.live.service_ref().mirror();
        let window = window_in_mirror(mirror, self.bus.as_str(), self.file_path.as_str());
        let Some(window) = window else {
            return self.say_command_notice(CommandNotice::Unavailable);
        };
        let bar = status_bar_of(mirror, &window);
        if bar.is_some_and(|bar| renamed(mirror, &bar)) {
            return self.say_command_notice(CommandNotice::Unavailable);
        }
        self.phrase.clear();
        let language = self.voice.language();
        // the fixed buffer never returns an error
        let _ = match bar {
            Some(bar) => write_bar(&mut self.phrase, mirror, &bar, language),
            None => write_status_bar(&mut self.phrase, std::iter::empty(), language),
        };
        self.say_response_command(cause)
    }
}
