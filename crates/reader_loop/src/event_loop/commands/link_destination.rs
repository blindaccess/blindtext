//! Reads the destination of the focus link.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::{Duration, Instant};

use crate::applications::AppQueries;
use crate::applications::RequestUri;
use accessible_mirror::{Mirror, option_flags};
use application_layer::queries::{AddressQueries, QueryRefusal, Reply};
use domain::{ObjectAddress, ObjectId, ReferenceObject, Role, TextFixed};
use messages::command_notice::CommandNotice;
use messages::link_destination::{KnownLink, write_link_destination};

use super::super::desk::{Answer, Desk};

/// How long an order of the user waits for a place among the questions in flight.
const PATIENCE_FOR_ROOM: Duration = Duration::from_secs(1);
/// No real page is this deep; it only bounds the way up.
const DEEPEST: usize = 64;

/// the destination requested from the bus and the link's name, while it arrives.
pub(in super::super) struct LinkRequest {
    request: RequestUri,
    uri: TextFixed<1024>,
    /// The mark of the whole name, to know it again.
    name_mark: u64,
    /// The focus and the link whose address was asked.
    asked: Option<(ObjectId, ObjectId)>,
    /// Until when a question that had no room is asked again.
    room_until: Instant,
    /// The question had no room, and has not gone out yet.
    is_unsent: bool,
    /// The link changed its name while it was asked, so this is the second question.
    is_retry: bool,
    cause: Option<u32>,
}

impl LinkRequest {
    pub(in super::super) fn new() -> Self {
        Self {
            request: RequestUri::default(),
            uri: TextFixed::new(),
            name_mark: 0,
            asked: None,
            room_until: Instant::now(),
            is_unsent: false,
            is_retry: false,
            cause: None,
        }
    }

    // Leave the question without an answer.
    pub(super) fn cancel(&mut self, service: &mut AppQueries) {
        self.is_unsent = false;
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

// The whole name of a link. Who says it cuts it, and tells that there is more.
fn name_of(mirror: &Mirror, link: ObjectId) -> Option<&str> {
    let view = mirror.accessible_object(link)?;
    view.as_domain().object_name
}

// The mark of the whole name of a link.
fn mark_of(mirror: &Mirror, link: ObjectId) -> u64 {
    let mut hasher = DefaultHasher::new();
    name_of(mirror, link).hash(&mut hasher);
    hasher.finish()
}

impl LinkRequest {
    /// requests the destination of the focus link; outside a link it says so immediately (f20.007).
    pub(super) fn ask(&mut self, desk: &mut Desk, has_lost_focus: bool) -> Answer {
        if has_lost_focus {
            return desk.notice(CommandNotice::NoFocus);
        }
        let cause = desk.new_cause();
        self.is_retry = false;
        self.room_until = Instant::now() + PATIENCE_FOR_ROOM;
        self.ask_link_destination(desk, cause)
    }

    fn ask_link_destination(&mut self, desk: &mut Desk, cause: u32) -> Answer {
        let (focus, link) = match link_of_focus(desk) {
            Some((focus, Around::Link(link))) => (focus, link),
            Some((_, Around::Unknown)) | None => {
                return desk.notice(CommandNotice::Unavailable);
            }
            Some((_, Around::Nothing)) => {
                desk.phrase.clear();
                // the fixed buffer never returns an error
                let _ = write_link_destination(&mut desk.phrase, None, desk.language);
                return Answer::Phrase(cause);
            }
        };
        let service = desk.live.service();
        let mirror = service.mirror();
        self.name_mark = mark_of(mirror, link);
        // The beginning of a path that does not fit would be another object.
        let source = mirror.reference(link).and_then(|(sender, path)| {
            ObjectAddress::from_reference(ReferenceObject { sender, path })
        });
        let sent = source.ok_or(QueryRefusal::Impossible).and_then(|source| {
            let source = source.as_reference();
            service.start_uri(&mut self.request, source.sender, source.path)
        });
        self.is_unsent = false;
        if let Err(refusal) = sent {
            if !refusal.lacks_room() || Instant::now() >= self.room_until {
                self.cause = None;
                return desk.notice(CommandNotice::Unavailable);
            }
            self.is_unsent = true;
        }
        self.asked = Some((focus, link));
        self.cause = Some(cause);
        Answer::Nothing
    }

    // The link that was asked may not be the one of the user any more. Gives what to say then.
    fn leave_old_link(&mut self, desk: &mut Desk, has_lost_focus: bool) -> Option<Answer> {
        if has_lost_focus {
            self.cancel(desk.live.service());
            return Some(Answer::Nothing);
        }
        let current = link_of_focus(desk);
        let asked = self.asked;
        if asked.is_some_and(|(focus, link)| current == Some((focus, Around::Link(link)))) {
            return None;
        }
        self.cancel(desk.live.service());
        // Another focus has its own announcement. The same one still waits for an answer.
        let is_same_focus = asked.map(|(focus, _)| focus) == current.map(|(focus, _)| focus);
        Some(if is_same_focus {
            desk.notice(CommandNotice::Unavailable)
        } else {
            Answer::Nothing
        })
    }

    /// collects the requested destination without blocking and says the link when it arrives.
    pub(super) fn advance(&mut self, desk: &mut Desk, has_lost_focus: bool) -> Answer {
        let Some(cause) = self.cause else {
            return Answer::Nothing;
        };
        if let Some(answer) = self.leave_old_link(desk, has_lost_focus) {
            return answer;
        }
        let asked = self.asked;
        if self.is_unsent {
            return self.ask_link_destination(desk, cause);
        }
        let state = desk
            .live
            .service()
            .advance_uri(&mut self.request, &mut self.uri);
        let uri = match state {
            Ok(Reply::Pending) => return Answer::Nothing,
            Ok(Reply::Ready(())) => self.uri.as_str(),
            // An answer that did not come is not a link without a destination.
            Ok(Reply::Unavailable) | Err(_) => {
                self.cause = None;
                return desk.notice(CommandNotice::Unavailable);
            }
        };
        // The page may have put another link in the same object meanwhile.
        let mark = asked.map(|(_, link)| mark_of(desk.live.service_ref().mirror(), link));
        if mark != Some(self.name_mark) {
            let is_retry = std::mem::replace(&mut self.is_retry, true);
            self.cause = None;
            if is_retry {
                return desk.notice(CommandNotice::Unavailable);
            }
            return self.ask_link_destination(desk, cause);
        }
        self.cause = None;
        say_destination(desk, asked.map(|(_, link)| link), (uri, self.uri.trimmed()));
        Answer::Phrase(cause)
    }
}

// Write the name of a link and where it goes, which may be cut.
fn say_destination(desk: &mut Desk, link: Option<ObjectId>, (uri, shortened): (&str, bool)) {
    desk.phrase.clear();
    let mirror = desk.live.service_ref().mirror();
    let link = Some(KnownLink {
        name: link.and_then(|link| name_of(mirror, link)),
        uri: Some(uri),
        shortened,
    });
    // the fixed buffer never returns an error
    let _ = write_link_destination(&mut desk.phrase, link, desk.language);
}

// The focus, and the link around it.
fn link_of_focus(desk: &Desk) -> Option<(ObjectId, Around)> {
    let mirror = desk.live.service_ref().mirror();
    let focus = mirror.id_of(desk.bus.as_str(), desk.path.as_str())?;
    Some((focus, link_around(mirror, focus)))
}

#[cfg(test)]
mod test_suite {
    use accessible_mirror::{LimitsMirror, interfaces::Interfaces};
    use domain::StateSet;

    use super::*;
    use accessible_mirror::test_objects::declare_old;

    const BUS: &str = ":1.7";

    // A link and a text inside it.
    fn page() -> (Mirror, ObjectId, ObjectId) {
        let mut mirror = Mirror::new(LimitsMirror::default()).unwrap();
        mirror.register_application(BUS).unwrap();
        for (path, parent, role) in [
            ("/link", "/page", Role::Link),
            ("/link/text", "/link", Role::Section),
        ] {
            let mut object = mirror.edit(BUS, path).unwrap();
            object.index_card("", "", 0, Some((BUS, parent)));
            object.role(role.number());
            object.states(StateSet::default());
            object.interfaces(Interfaces::default());
        }
        let link = mirror.id_of(BUS, "/link").unwrap();
        let text = mirror.id_of(BUS, "/link/text").unwrap();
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
            assert_eq!(name_of(&mirror, link), Some(name.as_str()));
            mark_of(&mirror, link)
        });
        assert_ne!(marks[0], marks[1]);
    }

    // However deep the text is, the answer is the link or that there is none, never a guess.
    #[test]
    fn a_link_is_found_at_any_depth() {
        let (mut mirror, link, _) = page();
        let mut add = |path: &str, parent: &str, role: Role| {
            let mut object = mirror.edit(BUS, path).unwrap();
            object.index_card("", "", 0, Some((BUS, parent)));
            object.role(role.number());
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
        let [inside, apart] = parents.map(|path| mirror.id_of(BUS, &path).unwrap());
        assert_eq!(link_around(&mirror, inside), Around::Link(link));
        assert_eq!(link_around(&mirror, apart), Around::Nothing);
    }
}
