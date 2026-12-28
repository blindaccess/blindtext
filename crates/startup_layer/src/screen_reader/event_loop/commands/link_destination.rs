//! Reads the destination of the focus link.

use std::error::Error;
use std::fmt::Write as _;
use std::hash::{DefaultHasher, Hash, Hasher};

use domain::{ObjectId, Role, TextFixed};
use infrastructure_atspi::input_event::ReferenceObject;
use infrastructure_atspi::mirror::{Mirror, table::option_flags};
use infrastructure_atspi::service::{RelatedNameState, RequestUri, ServiceMirror};
use messages::command_notice::CommandNotice;
use messages::link_destination::{KnownLink, write_link_destination};
use messages::speak_focus::MAXIMUM_BYTES_NAME;

use super::super::ReaderLoop;
use super::super::relations::Destination;

/// No real page is this deep; it only bounds the way up.
const DEEPEST: usize = 64;

/// the destination requested from the bus and the link's name, while it arrives.
pub(in super::super) struct LinkRequest {
    request: RequestUri,
    uri: TextFixed<1024>,
    object_name: TextFixed<MAXIMUM_BYTES_NAME>,
    /// The mark of the whole name, which may not fit in the other one.
    name_mark: u64,
    /// The focus and the link whose address was asked.
    asked: Option<(ObjectId, ObjectId)>,
    /// The link changed its name while it was asked, so this is the second question.
    is_retry: bool,
    cause: Option<u32>,
}

impl LinkRequest {
    pub(in super::super) fn new_item() -> Self {
        Self {
            request: RequestUri::new_item(),
            uri: TextFixed::new_item(),
            object_name: TextFixed::new_item(),
            name_mark: 0,
            asked: None,
            is_retry: false,
            cause: None,
        }
    }

    // Leave the question without an answer.
    pub(super) fn cancel(&mut self, service: &mut ServiceMirror) {
        if self.cause.take().is_some() {
            service.cancel_uri(&mut self.request);
        }
    }
}

/// What is known of the link around an object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Around {
    Link(ObjectId),
    Nothing,
    /// The application changed something on the way, and has not told what.
    Unknown,
}

/// The focus or one of its ancestors in the page, if it is a link.
fn link_around(mirror: &Mirror, focus: ObjectId) -> Around {
    let mut current = focus;
    for _ in 0..DEEPEST {
        let Some(view) = mirror.accessible_object(current) else {
            return Around::Unknown;
        };
        if view.obsolete(option_flags::OBSOLETE_ROLE) {
            return Around::Unknown;
        }
        if view.role == Role::Link {
            return Around::Link(current);
        }
        // a page is never inside a link
        if view.role == Role::DocumentWeb {
            return Around::Nothing;
        }
        if view.obsolete(option_flags::OBSOLETE_PARENT) {
            return Around::Unknown;
        }
        let Some(parent) = view.parent_node else {
            return Around::Nothing;
        };
        current = parent;
    }
    Around::Unknown
}

// The name of a link as it is said.
fn name_of(mirror: &Mirror, link: ObjectId) -> TextFixed<MAXIMUM_BYTES_NAME> {
    let mut name = TextFixed::new_item();
    let view = mirror.accessible_object(link);
    let current = view.and_then(|view| view.as_domain().object_name);
    let _ = name.write_str(current.unwrap_or_default());
    name
}

// The mark of the whole name of a link.
fn mark_of(mirror: &Mirror, link: ObjectId) -> u64 {
    let mut hasher = DefaultHasher::new();
    let view = mirror.accessible_object(link);
    view.and_then(|view| view.as_domain().object_name)
        .hash(&mut hasher);
    hasher.finish()
}

impl ReaderLoop {
    // The focus, and the link around it.
    fn link_of_focus(&self) -> Option<(ObjectId, Around)> {
        let mirror = self.live.service_ref().mirror();
        let focus = mirror.id_de(self.bus.as_str(), self.file_path.as_str())?;
        Some((focus, link_around(mirror, focus)))
    }

    /// requests the destination of the focus link; outside a link it says so immediately (f20.007).
    pub(super) fn say_link_destination(&mut self) -> Result<(), Box<dyn Error>> {
        let cause = self.origin_state.of_source(self.indicator.now_ns());
        self.commands.link.is_retry = false;
        self.ask_link_destination(cause)
    }

    fn ask_link_destination(&mut self, cause: u32) -> Result<(), Box<dyn Error>> {
        let (focus, link) = match self.link_of_focus() {
            Some((focus, Around::Link(link))) => (focus, link),
            Some((_, Around::Unknown)) | None => {
                return self.say_command_notice(CommandNotice::Unavailable);
            }
            Some((_, Around::Nothing)) => {
                self.phrase.clear();
                // the fixed buffer never returns an error
                let _ = write_link_destination(&mut self.phrase, None, self.voice.language());
                return self.say_response_command(cause);
            }
        };
        let service = self.live.service();
        let mirror = service.mirror();
        let pending = &mut self.commands.link;
        pending.object_name = name_of(mirror, link);
        pending.name_mark = mark_of(mirror, link);
        // The beginning of a path that does not fit would be another object.
        let source = mirror.reference(link).and_then(|(sender, file_path)| {
            Destination::desde(ReferenceObject { sender, file_path })
        });
        let started = source.is_some_and(|source| {
            let source = source.reference();
            service
                .start_uri(&mut pending.request, source.sender, source.file_path)
                .is_ok()
        });
        if !started {
            return self.say_command_notice(CommandNotice::Unavailable);
        }
        pending.asked = Some((focus, link));
        pending.cause = Some(cause);
        Ok(())
    }

    /// collects the requested destination without blocking and says the link when it arrives.
    pub(super) fn advance_link_destination(&mut self) -> Result<(), Box<dyn Error>> {
        let Some(cause) = self.commands.link.cause else {
            return Ok(());
        };
        let current = self.link_of_focus();
        let asked = self.commands.link.asked;
        if asked.is_none_or(|(focus, link)| current != Some((focus, Around::Link(link)))) {
            self.commands.link.cancel(self.live.service());
            // Another focus has its own announcement. The same one still waits for an answer.
            if asked.map(|(focus, _)| focus) == current.map(|(focus, _)| focus) {
                return self.say_command_notice(CommandNotice::Unavailable);
            }
            return Ok(());
        }
        let pending = &mut self.commands.link;
        let state = self
            .live
            .service()
            .advance_uri(&mut pending.request, &mut pending.uri);
        let uri = match state {
            Ok(RelatedNameState::InProgress) => return Ok(()),
            Ok(RelatedNameState::Completed) => pending.uri.as_str(),
            // An answer that did not come is not a link without a destination.
            Ok(RelatedNameState::Unsuccessful) | Err(_) => {
                pending.cause = None;
                return self.say_command_notice(CommandNotice::Unavailable);
            }
        };
        // The page may have put another link in the same object meanwhile.
        let mark = asked.map(|(_, link)| mark_of(self.live.service_ref().mirror(), link));
        if mark != Some(pending.name_mark) {
            let is_retry = std::mem::replace(&mut pending.is_retry, true);
            pending.cause = None;
            if is_retry {
                return self.say_command_notice(CommandNotice::Unavailable);
            }
            return self.ask_link_destination(cause);
        }
        self.phrase.clear();
        let link = Some(KnownLink {
            name: Some(pending.object_name.as_str()),
            uri: Some(uri),
            shortened: pending.uri.trimmed(),
        });
        // the fixed buffer never returns an error
        let _ = write_link_destination(&mut self.phrase, link, self.voice.language());
        pending.cause = None;
        self.say_response_command(cause)
    }
}

#[cfg(test)]
mod test_suite {
    use domain::StateSet;
    use infrastructure_atspi::mirror::LimitsMirror;
    use infrastructure_atspi::mirror::interfaces::Interfaces;

    use super::super::super::test_events::declare_old;
    use super::*;

    const BUS: &str = ":1.7";

    // A link and a text inside it.
    fn page() -> (Mirror, ObjectId, ObjectId) {
        let mut mirror = Mirror::new_item(LimitsMirror::default()).unwrap();
        mirror.register_application(BUS).unwrap();
        for (path, parent, role) in [
            ("/link", "/page", Role::Link),
            ("/link/text", "/link", Role::Section),
        ] {
            let mut object = mirror.edit(BUS, path).unwrap();
            object.index_card("", "", 0, Some((BUS, parent)));
            object.role(role.input_value());
            object.states(StateSet::default());
            object.interfaces(Interfaces::default());
        }
        let link = mirror.id_de(BUS, "/link").unwrap();
        let text = mirror.id_de(BUS, "/link/text").unwrap();
        (mirror, link, text)
    }

    // What changed on the way to the link leaves it unknown, instead of the one from before.
    #[test]
    fn a_link_is_followed_only_through_what_is_current() {
        let (mirror, link, text) = page();
        assert_eq!(link_around(&mirror, text), Around::Link(link));
        assert_eq!(link_around(&mirror, link), Around::Link(link));
        // the application says that the text has another parent, but not which one
        let (mut moved, _, text) = page();
        moved
            .edit(BUS, "/link/text")
            .unwrap()
            .index_card("", "", 0, None);
        assert_eq!(link_around(&moved, text), Around::Unknown);
        // or the link is another thing, and it does not say what
        let (mut changed, _, text) = page();
        declare_old(&mut changed, BUS, "/link", "accessible-role");
        assert_eq!(link_around(&changed, text), Around::Unknown);
    }

    // Two long names that only differ at their end are not the same link.
    #[test]
    fn the_end_of_a_long_name_counts() {
        let marks = ["A", "B"].map(|end| {
            let (mut mirror, link, _) = page();
            let name = "x".repeat(400) + end;
            let mut object = mirror.edit(BUS, "/link").unwrap();
            object.index_card(&name, "", 0, Some((BUS, "/page")));
            (mark_of(&mirror, link), name_of(&mirror, link))
        });
        assert_eq!(marks[0].1.as_str(), marks[1].1.as_str());
        assert_ne!(marks[0].0, marks[1].0);
    }

    // However deep the text is, the answer is the link or that there is none, never a guess.
    #[test]
    fn a_link_is_found_at_any_depth() {
        let (mut mirror, link, _) = page();
        let mut add = |path: &str, parent: &str, role: Role| {
            let mut object = mirror.edit(BUS, path).unwrap();
            object.index_card("", "", 0, Some((BUS, parent)));
            object.role(role.input_value());
            object.states(StateSet::default());
            object.interfaces(Interfaces::default());
        };
        add("/page", "/window", Role::DocumentWeb);
        add("/apart", "/page", Role::Section);
        let mut parents = ["/link/text".to_owned(), "/apart".to_owned()];
        for depth in 0..12 {
            for parent in &mut parents {
                let path = format!("{parent}/{depth}");
                add(&path, parent, Role::Section);
                *parent = path;
            }
        }
        let [inside, apart] = parents.map(|path| mirror.id_de(BUS, &path).unwrap());
        assert_eq!(link_around(&mirror, inside), Around::Link(link));
        assert_eq!(link_around(&mirror, apart), Around::Nothing);
    }
}
