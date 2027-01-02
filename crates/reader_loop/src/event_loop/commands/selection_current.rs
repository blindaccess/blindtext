//! Reads the focus's text selection: how many there are, the range of the first, and its text.

use std::time::{Duration, Instant};

use crate::applications::AppQueries;
use crate::applications::RequestSelectionText;
use accessible_mirror::{ViewObject, interfaces::Interface, option_flags};
use application_layer::queries::{
    AskedSelection, QueryRefusal, QuerySelectionText, SelectionDifference, SelectionQueries,
    StateSelectionText,
};
use domain::{ObjectId, ReferenceObject, TextFixed, whole_words};
use messages::language::SessionLanguage;
use messages::selection_text::{CurrentSelection, write_selection_current};

use super::super::{
    CAPACITY_TEXT,
    desk::{Answer, Desk},
};

/// the selected text requested from the bus, in three steps, and the cause of the request.
pub(in super::super) struct SelectionRequest {
    request: RequestSelectionText,
    text: TextFixed<1024>,
    /// Characters of the range that the focus gave.
    quantity: usize,
    focus: Option<ObjectId>,
    cause: Option<u32>,
    /// The step that did not fit among the questions in flight.
    waiting: Option<QuerySelectionText>,
    /// When the user asked.
    since: Instant,
}

/// The longest time that a step waits for room, which other answers leave much before.
const LONGEST_WAIT: Duration = Duration::from_secs(5);

impl SelectionRequest {
    // Tell whether the step goes on: it was sent, or it only has to wait for room.
    fn follow(&mut self, step: QuerySelectionText, refusal: Option<&QueryRefusal>) -> bool {
        let waits =
            refusal.is_some_and(QueryRefusal::lacks_room) && self.since.elapsed() < LONGEST_WAIT;
        self.waiting = waits.then_some(step);
        refusal.is_none() || waits
    }

    // Tell whether the user waits for its answer.
    pub(super) const fn is_asked(&self) -> bool {
        self.cause.is_some()
    }

    pub(in super::super) fn new() -> Self {
        Self {
            request: RequestSelectionText::default(),
            text: TextFixed::new(),
            quantity: 0,
            focus: None,
            cause: None,
            waiting: None,
            since: Instant::now(),
        }
    }

    // When its reading ends, if it goes through objects.
    pub(in super::super) fn deadline(&self) -> Option<Instant> {
        self.request.deadline()
    }

    // Leave the question without an answer.
    pub(super) fn cancel(&mut self, service: &mut AppQueries) {
        self.waiting = None;
        if self.cause.take().is_some() {
            service.cancel_selection_text(&mut self.request);
        }
    }
}

impl SelectionRequest {
    /// requests how many selections the focus text has (f20.006).
    pub(super) fn ask(
        &mut self,
        desk: &mut Desk,
        focus: Option<ObjectId>,
        readable: Option<ObjectId>,
    ) -> Answer {
        let cause = desk.new_cause();
        let Some(focus) = readable else {
            let selection = if is_focus_without_text(desk, focus) {
                CurrentSelection::Nothing
            } else {
                CurrentSelection::Unavailable
            };
            return say_selection_without_text(desk, cause, selection);
        };
        self.since = Instant::now();
        if !self.ask_selection(desk, QuerySelectionText::Quantity) {
            return say_selection_without_text(desk, cause, CurrentSelection::Unavailable);
        }
        self.focus = Some(focus);
        self.cause = Some(cause);
        Answer::Nothing
    }

    /// sends one step of the request to the focused object, now or when there is room; `false` if it
    /// cannot be sent.
    fn ask_selection(&mut self, desk: &mut Desk, search_query: QuerySelectionText) -> bool {
        let accessible_object = ReferenceObject {
            sender: desk.bus.as_str(),
            path: desk.path.as_str(),
        };
        let sent = desk.live.service().start_selection_text(
            &mut self.request,
            accessible_object,
            search_query,
        );
        self.follow(search_query, sent.as_ref().err())
    }

    /// collects each step without blocking and says the selection when it finishes.
    pub(super) fn advance(
        &mut self,
        desk: &mut Desk,
        focus: Option<ObjectId>,
        readable: Option<ObjectId>,
    ) -> Answer {
        let Some(cause) = self.cause else {
            return Answer::Nothing;
        };
        // Drop replies after focus changes.
        if readable != self.focus {
            let is_same = focus == self.focus;
            self.cancel(desk.live.service());
            // the user is still there, but the text cannot be read any more
            return if is_same {
                say_selection_without_text(desk, cause, CurrentSelection::Unavailable)
            } else {
                Answer::Nothing
            };
        }
        if let Some(search_query) = self.waiting {
            return self.go_on_with_selection(desk, cause, search_query);
        }
        let state = desk
            .live
            .service()
            .advance_selection_text(&mut self.request, &mut self.text);
        let step = match state {
            Ok(StateSelectionText::InProgress) => return Answer::Nothing,
            Ok(state) => self.next_step(&state),
            Err(_) => Step::Say(CurrentSelection::Unavailable),
        };
        let search_query = match step {
            Step::Ask(search_query) => search_query,
            Step::Say(selection) => {
                write_what_fits(&mut desk.phrase, selection, desk.language);
                self.cause = None;
                return Answer::Phrase(cause);
            }
        };
        self.go_on_with_selection(desk, cause, search_query)
    }

    // Ask for the next step, or say that the selection cannot be known.
    fn go_on_with_selection(
        &mut self,
        desk: &mut Desk,
        cause: u32,
        search_query: QuerySelectionText,
    ) -> Answer {
        if self.ask_selection(desk, search_query) {
            return Answer::Nothing;
        }
        self.cause = None;
        say_selection_without_text(desk, cause, CurrentSelection::Unavailable)
    }
}

// Tell whether the focus is surely something without text to select, such as a button.
fn is_focus_without_text(desk: &Desk, focus: Option<ObjectId>) -> bool {
    let mirror = desk.live.service_ref().mirror();
    focus
        .and_then(|id| mirror.accessible_object(id))
        .is_some_and(|view| is_without_text(&view))
}

fn say_selection_without_text(
    desk: &mut Desk,
    cause: u32,
    selection: CurrentSelection<'_>,
) -> Answer {
    write_what_fits(&mut desk.phrase, selection, desk.language);
    Answer::Phrase(cause)
}

// Write the selection. Numbers grow as words, so what does not fit is shortened, and says so.
fn write_what_fits(
    phrase: &mut TextFixed<CAPACITY_TEXT>,
    mut selection: CurrentSelection<'_>,
    language: SessionLanguage,
) {
    loop {
        phrase.clear();
        // the fixed buffer never returns an error
        let _ = write_selection_current(phrase, selection, language);
        let CurrentSelection::Text {
            content, shortened, ..
        } = &mut selection
        else {
            return;
        };
        let half = whole_words(&content[..content.floor_char_boundary(content.len() / 2)]);
        if !phrase.trimmed() || half.is_empty() {
            return;
        }
        (*content, *shortened) = (half, true);
    }
}

// Tell whether what is known of an object is current and says that it has no text to read.
fn is_without_text(view: &ViewObject<'_>) -> bool {
    let unsure = option_flags::OBSOLETE_ROLE
        | option_flags::OBSOLETE_STATES
        | option_flags::OBSOLETE_INTERFACES;
    !view.obsolete(unsure) && !view.role.is_private() && !view.interfaces.has(Interface::Text)
}

/// What to do with an answer: ask for the rest or say what is known.
enum Step<'a> {
    Ask(QuerySelectionText),
    Say(CurrentSelection<'a>),
}

impl SelectionRequest {
    // An answer that is missing or incomplete is never told as if nothing was selected.
    fn next_step(&mut self, state: &StateSelectionText) -> Step<'_> {
        match *state {
            StateSelectionText::Quantity(0) => Step::Say(CurrentSelection::Nothing),
            StateSelectionText::Quantity(1) => Step::Ask(QuerySelectionText::FirstRange),
            StateSelectionText::Quantity(quantity) => {
                Step::Say(CurrentSelection::Several(quantity))
            }
            StateSelectionText::ValueRange(range) => {
                self.quantity = range.sequence_length();
                Step::Ask(QuerySelectionText::Selected {
                    asked: range,
                    whole: range,
                })
            }
            StateSelectionText::Content => Step::Say(self.content()),
            _ => Step::Say(CurrentSelection::Unavailable),
        }
    }

    // The text that was read, unless the selection goes through too many objects.
    fn content(&self) -> CurrentSelection<'_> {
        let quantity = match self.request.difference() {
            Some(SelectionDifference::TooLong) => return CurrentSelection::TooLong,
            Some(SelectionDifference::Characters { added, .. }) => added,
            None => self.quantity,
        };
        CurrentSelection::Text {
            content: self.text.as_str(),
            quantity,
            shortened: self.text.trimmed() || self.request.is_short(),
        }
    }
}

#[cfg(test)]
mod test_suite {
    use accessible_mirror::interfaces::Interfaces;
    use application_layer::queries::QueryRefusal;
    use domain::Role;

    use super::*;
    use accessible_mirror::test_objects::mirror_with;

    // A field whose text cannot be read now may have something selected. A button never does.
    #[test]
    fn only_an_object_without_text_has_nothing_selected() {
        for (interface, expected) in [
            (Some(Interface::Text), false),
            (Some(Interface::Action), true),
            (None, true),
        ] {
            let mut mirror = mirror_with(":1.7", "/object", "", Role::FieldOfText);
            let mut interfaces = Interfaces::default();
            if let Some(interface) = interface {
                interfaces.add(interface);
            }
            let mut object = mirror.edit(":1.7", "/object").unwrap();
            object.interfaces(interfaces);
            let id = mirror.id_of(":1.7", "/object").unwrap();
            let view = mirror.accessible_object(id).unwrap();
            assert_eq!(is_without_text(&view), expected, "{interface:?}");
        }
    }

    // A step that does not fit waits, but not for ever, and one that is refused does not.
    #[test]
    fn a_step_without_room_goes_on() {
        let room = QueryRefusal::NoRoom;
        let mut selection = SelectionRequest::new();
        for step in [QuerySelectionText::Quantity, QuerySelectionText::FirstRange] {
            assert!(selection.follow(step, Some(&room)) && selection.waiting.is_some());
            assert!(selection.follow(step, None) && selection.waiting.is_none());
        }
        let gone = QueryRefusal::Omitted;
        assert!(!selection.follow(QuerySelectionText::Quantity, Some(&gone)));
        selection.since = selection.since.checked_sub(LONGEST_WAIT).unwrap();
        assert!(!selection.follow(QuerySelectionText::Quantity, Some(&room)));
        assert!(selection.waiting.is_none());
    }

    // Many numbers do not fit once they are words: the phrase then says that it was shortened.
    #[test]
    fn a_selection_that_does_not_fit_says_so() {
        let mut phrase = TextFixed::new();
        let numbers = "999 ".repeat(200);
        for (content, fits) in [("999 y 5", true), (numbers.as_str(), false)] {
            let selection = CurrentSelection::Text {
                content,
                quantity: content.len(),
                shortened: false,
            };
            write_what_fits(&mut phrase, selection, SessionLanguage::Spanish);
            assert!(!phrase.trimmed());
            assert_eq!(phrase.as_str().ends_with("recortado."), !fits, "{fits}");
        }
    }
}
