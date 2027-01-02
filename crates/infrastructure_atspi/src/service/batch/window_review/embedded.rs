//! Resolves the object characters of the document's hypertext.

use std::time::Instant;

use accessible_mirror::{MAXIMUM_TEXT, Mirror, interfaces::Interface, option_flags};
use domain::{
    ObjectId, PositionCursor, ReferenceObject, ReviewPoint, Role, TextFixed, object_current,
    whole_words,
};

use super::super::OBJECT_REPLACEMENT;
use super::super::hyperlink::RequestLink;
use super::super::selection_text::walk::width;
use super::WindowReviewSource;
use crate::service::ServiceMirror;
use application_layer::queries::{AskedLink, LinkQueries, Reply};

/// Links that one view resolves: those of a window, or those of a whole page.
const WINDOW_LINKS: usize = 64;
const PAGE_LINKS: usize = 4_096;
const EMBEDDED_NAME_BYTES: usize = MAXIMUM_TEXT;

// Keeps the marker's point and its validated offset.
#[derive(Clone, Copy)]
struct EmbeddedPoint {
    point: ReviewPoint,
    offset: PositionCursor,
    /// It had no answer the first time.
    repeated: bool,
}

// Identifies the object that provides the text or the alternative name.
pub(super) struct EmbeddedTarget {
    marker: EmbeddedPoint,
    pub(super) point: ReviewPoint,
    pub(super) object: ObjectId,
    pub(super) name: Box<str>,
    /// The name did not fit, and it is not whole.
    pub(super) is_cut: bool,
    pub(super) own_line: bool,
}

/// What is on its way about the current marker.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Asked {
    Object,
    /// The name of an object that is already known.
    Name(ObjectId),
    /// A name that has changed again since it was asked.
    OldName,
}

// Reuses a hypertext query for all the visible markers.
pub(super) struct DocumentLinks {
    pending: Vec<EmbeddedPoint>,
    next: usize,
    request: RequestLink,
    current: Option<EmbeddedPoint>,
    asked: Asked,
    /// Some markers were left without their object.
    pub(super) unfinished: bool,
    pub(super) targets: Vec<EmbeddedTarget>,
}

impl DocumentLinks {
    // Stores the markers of the lines that offer hypertext.
    pub(super) fn new(mirror: &Mirror, sources: &[WindowReviewSource], expanded: bool) -> Self {
        let limit = if expanded { PAGE_LINKS } else { WINDOW_LINKS };
        let mut pending: Vec<_> = sources
            .iter()
            .filter(|source| has_hypertext(mirror, source.id))
            .flat_map(embedded_points)
            .take(limit + 1)
            .collect();
        let unfinished = pending.len() > limit;
        pending.truncate(limit);
        Self {
            pending,
            next: 0,
            request: RequestLink::new(),
            current: None,
            asked: Asked::Object,
            unfinished,
            targets: Vec::new(),
        }
    }

    // Resolve again the markers of an object whose text has just been read again.
    pub(super) fn read_again(&mut self, mirror: &Mirror, source: &WindowReviewSource) {
        let elsewhere = |point: &ReviewPoint| point.object != source.id;
        self.targets.retain(|target| elsewhere(&target.point));
        self.pending.drain(..self.next);
        self.next = 0;
        self.pending.retain(|marker| elsewhere(&marker.point));
        // The answer to a marker of the old text is not taken.
        self.current = self.current.filter(|marker| elsewhere(&marker.point));
        if has_hypertext(mirror, source.id) {
            self.pending.extend(embedded_points(source));
        }
    }

    // Look again for an object whose name has changed.
    pub(super) fn forget_target(&mut self, object: ObjectId) -> bool {
        let count = self.targets.len();
        for target in self
            .targets
            .extract_if(.., |target| target.object == object)
        {
            self.pending.push(target.marker);
        }
        let is_asked = self.asked == Asked::Name(object);
        if is_asked {
            self.asked = Asked::OldName;
        }
        is_asked || self.targets.len() < count
    }

    // Collects the replies and opens at most one query at a time.
    pub(super) fn advance(&mut self, service: &mut ServiceMirror, deadline: Instant) -> bool {
        while Instant::now() < deadline {
            if let Some(marker) = self.current {
                if !self.accept_link(service, marker) {
                    return false;
                }
            } else if !self.start_next(service) {
                return true;
            }
        }
        self.unfinished |= self.has_waiting();
        self.cancel(service);
        true
    }

    // Tell whether some marker has no answer yet.
    pub(super) fn has_waiting(&self) -> bool {
        self.current.is_some() || self.next < self.pending.len()
    }

    // Requests the link of the next point if the source is still published.
    fn start_next(&mut self, service: &mut ServiceMirror) -> bool {
        let Some(&marker) = self.pending.get(self.next) else {
            return false;
        };
        self.next += 1;
        let Some((sender, path)) = service.mirror().reference(marker.point.object) else {
            return true;
        };
        let sender = sender.to_owned();
        let path = path.to_owned();
        let source = ReferenceObject {
            sender: &sender,
            path: &path,
        };
        match service.start_link_object_at_offset(&mut self.request, source, marker.offset) {
            Ok(true) => self.current = Some(marker),
            Ok(false) | Err(_) => self.leave(marker),
        }
        self.asked = Asked::Object;
        true
    }

    // Ask again about a marker without an answer. The second time the view is left unfinished.
    fn leave(&mut self, marker: EmbeddedPoint) {
        if marker.repeated {
            self.unfinished = true;
        } else {
            let repeated = true;
            self.pending.push(EmbeddedPoint { repeated, ..marker });
        }
    }

    // Accepts only a current child from the same provider.
    fn accept_link(&mut self, service: &mut ServiceMirror, marker: EmbeddedPoint) -> bool {
        let mut name = TextFixed::<EMBEDDED_NAME_BYTES>::new();
        let state = service.advance_link(&mut self.request, &mut name);
        if matches!(state, Ok(Reply::Pending)) {
            return false;
        }
        self.current = None;
        let asked = std::mem::replace(&mut self.asked, Asked::Object);
        if asked == Asked::OldName {
            self.pending.push(marker);
            return true;
        }
        if !matches!(state, Ok(Reply::Ready(()))) {
            self.leave(marker);
            return true;
        }
        let path = self.request.path_anchor();
        let mut target = match public_child(service.mirror(), marker, path) {
            Ok(target) => target,
            Err(LeftOut::Excluded) => return true,
            Err(LeftOut::Unknown) => {
                self.leave(marker);
                return true;
            }
        };
        // A name that an event brought meanwhile is newer than the answer.
        let is_old = has_old_name(service.mirror(), target.object);
        if is_old && asked == Asked::Object {
            if service.start_link_name(&mut self.request).is_ok() {
                self.asked = Asked::Name(target.object);
                self.current = Some(marker);
            } else {
                self.leave(marker);
            }
            return true;
        }
        if is_old {
            target.is_cut = name.trimmed();
            target.name = whole_name(name.as_str(), target.is_cut).into();
        }
        self.unfinished |= target.is_cut;
        self.add_target(target);
        true
    }

    // Keep the object of a marker once. Repeated in every marker of its parent, and so on for its
    // own objects, a small page would grow without end.
    fn add_target(&mut self, target: EmbeddedTarget) {
        if !self
            .targets
            .iter()
            .any(|known| known.object == target.object)
        {
            self.targets.push(target);
        }
    }

    // Cancels the marker in flight and keeps those already resolved.
    pub(super) fn cancel(&mut self, service: &mut ServiceMirror) {
        service.cancel_link(&mut self.request);
        self.current = None;
    }
}

// Queries Hypertext only on objects that declared the interface.
fn has_hypertext(mirror: &Mirror, object: ObjectId) -> bool {
    mirror.accessible_object(object).is_some_and(|view| {
        !view.obsolete(option_flags::OBSOLETE_INTERFACES)
            && view.interfaces.has(Interface::Hypertext)
    })
}

// Converts UTF-8 offsets to the provider's character positions.
fn embedded_points(source: &WindowReviewSource) -> impl Iterator<Item = EmbeddedPoint> + '_ {
    source.content.iter().flat_map(move |content| {
        content.fragments.iter().flat_map(move |fragment| {
            let text = fragment.text.as_str();
            let is_wide = fragment.is_wide;
            text.chars()
                .scan(0, move |place, character| {
                    let index = *place;
                    *place += width(character, is_wide);
                    Some((index, character))
                })
                .filter_map(move |(index, character)| {
                    if character != OBJECT_REPLACEMENT {
                        return None;
                    }
                    let offset = fragment.range_extent.start().checked_add(index)?;
                    let position = PositionCursor::new(offset, fragment.range_extent.end()).ok()?;
                    Some(EmbeddedPoint {
                        point: ReviewPoint {
                            object: source.id,
                            offset,
                        },
                        offset: position,
                        repeated: false,
                    })
                })
        })
    })
}

// The mirror may only have the name that an object had before.
fn has_old_name(mirror: &Mirror, object: ObjectId) -> bool {
    let view = mirror.accessible_object(object);
    view.is_some_and(|view| view.obsolete(option_flags::OBSOLETE_NAME))
}

/// Why the object of a marker is not read.
#[derive(Debug)]
enum LeftOut {
    /// It is not to be read.
    Excluded,
    /// Its card has not come yet.
    Unknown,
}

// The mirror cuts a name that is too long, and does not keep whether it did.
const fn may_be_cut(name: &str) -> bool {
    name.len() > MAXIMUM_TEXT - char::MAX_LEN_UTF8
}

// A name without the word that was cut, which could be half of a number.
fn whole_name(name: &str, is_cut: bool) -> &str {
    if is_cut { whole_words(name) } else { name }
}

// Verifies the parent relationship and excludes password fields.
fn public_child(
    mirror: &Mirror,
    marker: EmbeddedPoint,
    path: &str,
) -> Result<EmbeddedTarget, LeftOut> {
    let point = marker.point;
    let (sender, _) = mirror.reference(point.object).ok_or(LeftOut::Unknown)?;
    let object = mirror.id_of(sender, path).ok_or(LeftOut::Unknown)?;
    let view = mirror.accessible_object(object).ok_or(LeftOut::Unknown)?;
    if view.obsolete(
        option_flags::OBSOLETE_PARENT | option_flags::OBSOLETE_ROLE | option_flags::OBSOLETE_STATES,
    ) {
        return Err(LeftOut::Unknown);
    }
    if view.parent_node != Some(point.object)
        || view.role.is_private()
        || !object_current(view.states)
    {
        return Err(LeftOut::Excluded);
    }
    // Let a nonempty frame announce its title with its first content line.
    if view.role == Role::DocumentWeb && view.amount_children.is_some_and(|count| count > 0) {
        return Err(LeftOut::Excluded);
    }
    let name = view.as_domain().object_name.unwrap_or_default();
    let is_cut = may_be_cut(name);
    Ok(EmbeddedTarget {
        marker,
        point,
        object,
        name: whole_name(name, is_cut).into(),
        is_cut,
        own_line: matches!(
            view.role,
            Role::SpreadsheetCell
                | Role::HeaderOfColumn
                | Role::HeaderOfRow
                | Role::HeaderOfColumnOfTable
                | Role::HeaderOfRowOfTable
        ),
    })
}

#[cfg(test)]
mod tests {
    // Half of a number is not said, and a name that fits is not touched.
    #[test]
    fn a_name_that_was_cut_leaves_its_last_word() {
        assert_eq!(super::whole_name("Total 1500", true), "Total");
        assert_eq!(super::whole_name("Total 1500", false), "Total 1500");
        assert!(super::may_be_cut(&"x".repeat(super::MAXIMUM_TEXT)));
        assert!(!super::may_be_cut("Total 1500"));
    }

    use std::sync::Arc;

    use accessible_mirror::{LimitsMirror, interfaces::Interfaces};
    use domain::{RangeText, StateSet};

    use std::fmt::Write as _;

    use super::*;
    use crate::review_content::{FragmentReview, WindowReviewContent};
    use application_layer::queries::StateReview;

    // A paragraph with an image in the middle of its text.
    fn paragraph() -> (Mirror, WindowReviewSource) {
        let mut mirror = Mirror::new(LimitsMirror::default()).unwrap();
        mirror.register_application(":1.1").unwrap();
        for (path, parent, role) in [
            ("/text", "/page", Role::Paragraph),
            ("/image", "/text", Role::AccessibleImage),
        ] {
            let mut object = mirror.edit(":1.1", path).unwrap();
            let mut interfaces = Interfaces::default();
            interfaces.add(Interface::Hypertext);
            object.index_card("Offline", "", 0, Some((":1.1", parent)));
            object.role(role.number());
            object.states(StateSet::default());
            object.interfaces(interfaces);
        }
        let mut text = TextFixed::new();
        write!(text, "one {OBJECT_REPLACEMENT} two").unwrap();
        let fragment = FragmentReview {
            range_extent: RangeText::new(0, 9, 9).unwrap(),
            text,
            strip_off: None,
            is_wide: false,
        };
        let source = WindowReviewSource {
            id: mirror.id_of(":1.1", "/text").unwrap(),
            content: Some(Arc::new(WindowReviewContent {
                fragments: vec![fragment],
                x: None,
                status: StateReview::CompleteState,
            })),
        };
        (mirror, source)
    }

    // While the object of a mark is not known, or nobody has asked for it, the page is not whole.
    #[test]
    fn a_mark_without_its_object_is_waiting() {
        let (mirror, source) = paragraph();
        let mut links = DocumentLinks::new(&mirror, std::slice::from_ref(&source), true);
        assert!(links.has_waiting());
        links.next = links.pending.len();
        links.current = links.pending.first().copied();
        assert!(links.has_waiting());
        links.current = None;
        assert!(!links.has_waiting());
        assert!(!DocumentLinks::new(&mirror, &[], true).has_waiting());
    }

    // An emoji takes two places in the text of some providers, and one in the others.
    #[test]
    fn a_mark_after_an_emoji_is_in_its_place() {
        let (mut mirror, mut source) = paragraph();
        for (length, place, is_wide) in [(3, 2, true), (2, 1, false)] {
            let mut text = TextFixed::new();
            write!(text, "😀{OBJECT_REPLACEMENT}").unwrap();
            source.content = Some(Arc::new(WindowReviewContent {
                fragments: vec![FragmentReview {
                    range_extent: RangeText::new(0, length, length).unwrap(),
                    text,
                    strip_off: None,
                    is_wide,
                }],
                x: None,
                status: StateReview::CompleteState,
            }));
            let sources = std::slice::from_ref(&source);
            let links = DocumentLinks::new(&mirror, sources, false);
            let offsets: Vec<_> = links.pending.iter().map(|it| it.point.offset).collect();
            assert_eq!(offsets, [place]);
        }
        mirror.invalidate_data(source.id, option_flags::OBSOLETE_INTERFACES);
        assert!(
            DocumentLinks::new(&mirror, &[source], false)
                .pending
                .is_empty()
        );
    }

    // The objects of a text are looked for again when it changes, or when they change their name.
    #[test]
    fn a_change_looks_for_the_objects_again() {
        let (mirror, source) = paragraph();
        let image = mirror.id_of(":1.1", "/image").unwrap();
        let mut links = DocumentLinks::new(&mirror, std::slice::from_ref(&source), false);
        for change in 0..2 {
            assert_eq!(links.pending.len() - links.next, 1);
            let marker = links.pending[links.next];
            links.next = links.pending.len();
            // the same object at another marker is not taken again
            for _ in 0..2 {
                let target = public_child(&mirror, marker, "/image").unwrap();
                assert_eq!(&*target.name, "Offline");
                links.add_target(target);
            }
            assert_eq!(links.targets.len(), 1);
            if change == 0 {
                links.read_again(&mirror, &source);
            } else {
                assert!(!links.forget_target(source.id));
                assert!(links.forget_target(image));
            }
            assert!(links.targets.is_empty());
        }
    }

    // The mirror kept the beginning of a name, whose last word is left out. The image still tells that it
    // is not whole, and one whose name is only that word does not.
    #[test]
    fn an_image_with_a_long_name_is_not_whole() {
        for (rest, is_cut) in [("x".repeat(4100), true), (String::new(), false)] {
            let (mut mirror, source) = paragraph();
            let mut image = mirror.edit(":1.1", "/image").unwrap();
            let name = format!("Total {rest}");
            image.index_card(&name, "", 0, Some((":1.1", "/text")));
            let links = DocumentLinks::new(&mirror, &[source], false);
            let target = public_child(&mirror, links.pending[0], "/image").unwrap();
            assert_eq!((target.name.trim_end(), target.is_cut), ("Total", is_cut));
        }
    }

    // Two failures leave the view unfinished, so that the whole page asks again.
    #[test]
    fn an_object_that_never_answers_leaves_the_view_unfinished() {
        let (mirror, source) = paragraph();
        let mut links = DocumentLinks::new(&mirror, &[source], false);
        for unfinished in [false, true] {
            let marker = links.pending[links.next];
            links.next += 1;
            links.leave(marker);
            assert_eq!(links.unfinished, unfinished);
        }
        assert_eq!(links.next, links.pending.len());
    }

    // A name that changes while it is asked makes the answer old.
    #[test]
    fn a_name_that_changes_again_is_asked_again() {
        let (mirror, source) = paragraph();
        let image = mirror.id_of(":1.1", "/image").unwrap();
        let text = source.id;
        let mut links = DocumentLinks::new(&mirror, &[source], false);
        links.asked = Asked::Name(image);
        assert!(!links.forget_target(text));
        assert!(links.asked == Asked::Name(image));
        assert!(links.forget_target(image));
        assert!(links.asked == Asked::OldName);
    }

    // A name that is known to be old is asked, and never said.
    #[test]
    fn an_old_name_is_not_said() {
        let (mut mirror, source) = paragraph();
        let image = mirror.id_of(":1.1", "/image").unwrap();
        let links = DocumentLinks::new(&mirror, &[source], false);
        assert!(!has_old_name(&mirror, image));
        mirror.invalidate_data(image, option_flags::OBSOLETE_NAME);
        assert!(has_old_name(&mirror, image));
        let target = public_child(&mirror, links.pending[0], "/image").unwrap();
        assert!(target.name.is_empty());
    }
}
