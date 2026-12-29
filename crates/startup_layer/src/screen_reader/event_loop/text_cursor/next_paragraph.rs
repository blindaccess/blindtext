//! The cursor that goes to another paragraph.
//!
//! Writer gives an object of its own to each paragraph, also to the ones in the cells of a table, and
//! the focus goes there with the cursor. For the user it is one text, so the answer is the text of
//! the new place and not the role of the object.

use std::error::Error;
use std::time::{Duration, Instant};

use domain::{ObjectId, Role, State, TextGranularity};
use infrastructure_atspi::input_event::ReferenceObject;
use infrastructure_atspi::mirror::ViewObject;
use infrastructure_atspi::service::ErrorService;
use messages::speak_focus::FocusParts;

use super::super::batch::Said;
use super::{AT_CARET, MovementCursor, ReaderLoop};
use application_layer::navigation_keys::{Navigation, NavigationKeys};

/// How long the cursor may come after the focus. Then the application is asked where it is.
const CURSOR_DELAY: Duration = Duration::from_millis(100);

/// What is known of the cursor that comes with a focus.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Arrival {
    #[default]
    None,
    /// The focus went to an object that is not known yet.
    Unknown,
    /// It is a paragraph, whose first place has not been read.
    Here(Instant),
}

/// What was said just before a text, which goes after it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Context {
    #[default]
    None,
    /// The way to the new paragraph.
    Way,
    /// The answer of «where am I», which any key leaves behind.
    Answer,
}

/// The paragraph of the last focus, and whether the cursor has just come to it.
#[derive(Default)]
pub(super) struct NextParagraph {
    /// The window whose text had the focus.
    window: Option<ObjectId>,
    arrival: Arrival,
    context: Context,
}

/// The keys that wait for their movement, kept while the focus goes to a paragraph.
pub(in super::super) struct KeptKeys {
    navigation: NavigationKeys,
    /// The new object is already known to be a paragraph.
    is_known: bool,
    /// An arrow brought the cursor, or it comes from another paragraph of the same text.
    pub(in super::super) same_text: bool,
}

impl NextParagraph {
    // Another focus comes, and the first place of this one is no longer waited for.
    pub(super) const fn leave(&mut self) {
        self.arrival = Arrival::None;
        self.context = Context::None;
    }

    // Tell whether the text goes after what was said before. It does only once.
    pub(super) fn take_context(&mut self) -> bool {
        std::mem::take(&mut self.context) != Context::None
    }

    // Tell whether a text of «where am I» was on its way, which the new key does not want.
    fn leave_answer(&mut self) -> bool {
        self.context == Context::Answer && self.take_context()
    }

    // The first place is read whole when no arrow asked for less, as after Tab or Enter.
    pub(super) fn take_arrival(
        &mut self,
        navigation: Option<Navigation>,
        arrival_ns: u64,
    ) -> Option<Navigation> {
        let arrival = std::mem::take(&mut self.arrival);
        navigation.or_else(|| {
            (arrival != Arrival::None).then_some(Navigation {
                arrival_ns,
                granularity: TextGranularity::Line,
                selection: false,
            })
        })
    }

    // Nothing is read of an object before it is known.
    pub(super) fn is_unknown(&self) -> bool {
        self.arrival == Arrival::Unknown
    }

    // Tell whether the way to the paragraph is still being said.
    pub(super) fn has_context(&self) -> bool {
        self.context != Context::None
    }

    // Tell whether the cursor of this paragraph did not come.
    fn is_overdue(&self, now: Instant) -> bool {
        matches!(self.arrival, Arrival::Here(since) if now.duration_since(since) > CURSOR_DELAY)
    }
}

// A paragraph or a title of a text that can be written.
fn is_paragraph(view: &ViewObject<'_>) -> bool {
    matches!(view.role, Role::Paragraph | Role::Title) && view.states.includes(State::Editable)
}

impl ReaderLoop {
    // Tell whether the cursor came to a paragraph after a key, such as Tab or Enter.
    pub(super) fn brought_to_paragraph(&self, key_ns: u64) -> bool {
        let cursor = &self.spoken_text;
        let movement = cursor.movement_pending.as_ref();
        cursor.next_paragraph.arrival != Arrival::None
            && movement.is_some_and(|movement| self.indicator.nanos_of(movement.hour) >= key_ns)
    }

    // Tell whether the focus is a paragraph, or nothing if the mirror does not know it yet.
    fn focus_is_paragraph(&self) -> Option<bool> {
        let mirror = self.live.service_ref().mirror();
        let id = mirror.id_of(self.bus.as_str(), self.file_path.as_str())?;
        mirror.accessible_object(id).map(|view| is_paragraph(&view))
    }

    // Tell whether the cursor moved inside one text, and note the window of its new paragraph.
    fn moved_in_text(&mut self, window: Option<ObjectId>) -> bool {
        let now_ns = self.indicator.now_ns();
        let cursor = &mut self.spoken_text;
        let before = std::mem::replace(&mut cursor.next_paragraph.window, window);
        window.is_some() && (before == window || cursor.navigation.waits(now_ns))
    }

    // Before a focus that is or may be a paragraph, keep the keys that wait for the cursor.
    pub(in super::super) fn leave_paragraph(
        &mut self,
        window: Option<ObjectId>,
    ) -> Option<KeptKeys> {
        let is_known = match self.focus_is_paragraph() {
            Some(false) => {
                self.spoken_text.next_paragraph.window = None;
                return None;
            }
            is_paragraph => is_paragraph.is_some(),
        };
        let same_text = is_known && self.moved_in_text(window);
        Some(KeptKeys {
            navigation: std::mem::take(&mut self.spoken_text.navigation),
            is_known,
            same_text,
        })
    }

    // The focus is in the paragraph, whose first place will be read. Without keys it is not one.
    pub(in super::super) fn enter_paragraph(&mut self, keys: Option<KeptKeys>) {
        let Some(keys) = keys else {
            return;
        };
        let has_context = keys.is_known && !(keys.same_text && self.phrase.is_empty());
        let cursor = &mut self.spoken_text;
        cursor.navigation = keys.navigation;
        // The same column of another paragraph has not been read.
        cursor.navigation.forget_offset();
        cursor.next_paragraph.context = if has_context {
            Context::Way
        } else {
            Context::None
        };
        cursor.next_paragraph.arrival = if keys.is_known {
            Arrival::Here(Instant::now())
        } else {
            Arrival::Unknown
        };
    }

    // The object of the focus is known by now. Tell whether its text is read without its role.
    fn meet_paragraph(&mut self) -> bool {
        let is_paragraph = self.focus_is_paragraph() == Some(true);
        let window = self.pane_of_focus().filter(|_| is_paragraph);
        let same_text = self.moved_in_text(window);
        let cursor = &mut self.spoken_text;
        if cursor.next_paragraph.arrival != Arrival::Unknown {
            return false;
        }
        if !is_paragraph {
            cursor.next_paragraph.leave();
            cursor.navigation.clear();
            return false;
        }
        cursor.next_paragraph.arrival = Arrival::Here(Instant::now());
        cursor.next_paragraph.context = if same_text {
            Context::None
        } else {
            Context::Way
        };
        same_text
    }

    // The object of a focus is known now. The text of a paragraph takes the place of its role.
    pub(in super::super) fn said_of_met_focus(&mut self, said: Said) -> Said {
        if !self.meet_paragraph() {
            return said;
        }
        self.remember_deferred_focus();
        let hides_states = true;
        Said {
            parts: FocusParts {
                hides_states,
                ..FocusParts::BOTH
            },
            annotated: true,
        }
    }

    // Read the place where the application says that its cursor is, when it did not say it by itself.
    pub(in super::super) fn look_for_cursor(&mut self) {
        let now = Instant::now();
        let cursor = &mut self.spoken_text;
        if cursor.movement_pending.is_none() && cursor.next_paragraph.is_overdue(now) {
            cursor.movement_pending = Some(MovementCursor {
                hour: now,
                displacement: AT_CARET,
                operating_system: false,
            });
        }
    }

    // Say the line of the cursor after «where am I». The role of a paragraph tells nothing of it.
    pub(in super::super) fn add_line_of_paragraph(&mut self) {
        if self.focus_is_paragraph() != Some(true) {
            return;
        }
        let hour = Instant::now();
        let navigation = Navigation {
            arrival_ns: self.indicator.nanos_of(hour),
            granularity: TextGranularity::Line,
            selection: false,
        };
        let movement = MovementCursor {
            hour,
            displacement: AT_CARET,
            operating_system: false,
        };
        self.request_place(movement, navigation);
        self.spoken_text.next_paragraph.context = Context::Answer;
    }

    // A new key leaves the line of «where am I» without being said, but not its own movement.
    pub(in super::super) fn leave_line_of_answer(&mut self) {
        let cursor = &mut self.spoken_text;
        let is_left = cursor.next_paragraph.leave_answer();
        if is_left && cursor.movement_pending.is_none() && cursor.movement_next.is_none() {
            self.cancel_text_cursor();
        }
    }

    // Ask for the text of a place, or of the cursor if nobody told its place.
    pub(super) fn start_place(
        &mut self,
        source: ReferenceObject<'_>,
        displacement: i32,
        navigation: Navigation,
    ) -> Result<(), ErrorService> {
        let request = &mut self.spoken_text.request;
        let (service, granularity) = (self.live.service(), navigation.granularity);
        if displacement == AT_CARET {
            return service.start_text_at_caret(request, source, granularity);
        }
        let (bus, file_path) = (source.sender, source.file_path);
        service.start_text(request, bus, file_path, displacement, granularity)
    }

    // The place of the received text. The application may have had to tell it first.
    pub(super) fn told_place(&mut self, asked: i32) -> i32 {
        let place = self.spoken_text.request.known_offset().unwrap_or(asked);
        self.spoken_text.cursor.get_or_insert(place);
        place
    }

    // Say the text of the place after what was said of the way to it, such as the table it is in.
    pub(in super::super) fn add_text_to_context(
        &mut self,
        cause: u32,
        granularity: TextGranularity,
        displacement: i32,
    ) -> Result<(), Box<dyn Error>> {
        let mark = self.voice.mark_of_now();
        if !self.enqueue_change_focus()? {
            self.counters.rejections_queue += 1;
            self.keep_refused_answer(cause, Some((granularity, displacement)), mark);
            self.keep_after_context();
        } else if granularity == TextGranularity::Line {
            self.note_line_heard();
        }
        Ok(())
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    const KEY_RIGHT: u32 = 0xFF53;
    const TIME_NS: u64 = 1_000_000_000;

    // Give the arrow that waits, as the application answers it.
    fn arrow() -> Option<Navigation> {
        let mut keys = NavigationKeys::default();
        assert!(keys.press(KEY_RIGHT, 0, TIME_NS));
        keys.take(TIME_NS, 0, false)
    }

    fn arrived() -> NextParagraph {
        NextParagraph {
            arrival: Arrival::Here(Instant::now()),
            ..NextParagraph::default()
        }
    }

    // Tab and Enter ask for no unit, and an arrow asks for its own.
    #[test]
    fn a_new_paragraph_is_read_whole_unless_an_arrow_asks_for_less() {
        let line = arrived().take_arrival(None, TIME_NS).unwrap();
        assert_eq!(line.granularity, TextGranularity::Line);
        let letter = arrived().take_arrival(arrow(), TIME_NS).unwrap();
        assert_eq!(letter.granularity, TextGranularity::Character);
    }

    // Later movements without a key are of the program.
    #[test]
    fn only_the_first_place_is_read_without_an_arrow() {
        let mut next = arrived();
        assert!(next.take_arrival(None, TIME_NS).is_some());
        assert!(next.take_arrival(None, TIME_NS).is_none());
        let mut left = arrived();
        left.leave();
        assert!(left.take_arrival(None, TIME_NS).is_none());
    }

    // The application is asked for a cursor that does not come.
    #[test]
    fn a_paragraph_does_not_wait_for_ever_for_its_cursor() {
        let mut next = arrived();
        let now = Instant::now();
        assert!(!next.is_overdue(now));
        assert!(next.is_overdue(now + CURSOR_DELAY * 2));
        next.take_arrival(None, TIME_NS);
        assert!(!next.is_overdue(now + CURSOR_DELAY * 2));
    }

    #[test]
    fn the_text_goes_after_the_context_only_once() {
        for context in [Context::Way, Context::Answer] {
            let mut next = NextParagraph {
                context,
                ..arrived()
            };
            assert!(next.take_context());
            assert!(!next.take_context());
        }
    }

    // The way to a paragraph is still heard before its text when another key comes.
    #[test]
    fn a_key_only_leaves_the_line_of_an_answer() {
        for (context, is_left) in [
            (Context::None, false),
            (Context::Way, false),
            (Context::Answer, true),
        ] {
            let mut next = NextParagraph {
                context,
                ..arrived()
            };
            assert_eq!(next.leave_answer(), is_left, "{context:?}");
            assert_eq!(next.has_context(), context == Context::Way, "{context:?}");
        }
    }
}
