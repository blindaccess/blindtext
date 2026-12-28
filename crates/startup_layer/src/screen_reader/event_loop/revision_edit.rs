//! Associates the keyboard editing operations with the AT-SPI focus change.

mod copied;

use std::collections::VecDeque;
use std::error::Error;
use std::fmt::Write as _;

use domain::{EchoMode, EditionConfirmed, Role, TextFixed};
use infrastructure_atspi::input_event::{AtspiEvent, ChangeText, ReferenceObject};
use infrastructure_wayland::keyboard::EventKeyboard;
use messages::revision_edit::{EditedText, write_edition};

use super::{
    ReaderLoop,
    batch::object_of_mirror,
    confirmed_echo::VALIDITY,
    reverberation::allows_echo,
    text_cursor::{Author, MASK_CONTROL, event_in_focus},
};
use crate::screen_reader::origin_state::Key;

const CAPACITY: usize = 8;
const CAPACITY_TEXT: usize = 256;
/// How long a key waits for what it changes, as the echo does.
const VALIDITY_NS: u64 = VALIDITY.as_secs() * 1_000_000_000;
const BACKSPACE: u32 = 0xFF08;
const SUPPRESS_ACTION: u32 = 0xFFFF;
const SUPPRESS_NUMERIC: u32 = 0xFF9F;
const SEPARATOR_PARAGRAPH_QT: char = '\u{2029}';

#[derive(Clone, Copy)]
struct Order {
    revision_edit: EditionConfirmed,
    key_button: Key,
    /// When the first letter after it was typed.
    typed_ns: Option<u64>,
}

struct Change {
    hour: u64,
    insertion: bool,
    spoken_text: TextFixed<CAPACITY_TEXT>,
}

impl Change {
    fn of_event(
        input_event: &AtspiEvent<'_>,
        hour: u64,
        is_qt: impl FnOnce() -> bool,
    ) -> Option<Self> {
        let insertion = input_event.change_text_without_mark_of_system()? == ChangeText::Insertion;
        let mut spoken_text = TextFixed::new_item();
        if let Some(contents_value) = input_event.text_of_value() {
            let _ = spoken_text.write_str(text_for_edition(contents_value, insertion, is_qt));
            spoken_text.drop_cut_word();
        }
        if spoken_text.is_empty() && input_event.data2 <= 0 {
            return None;
        }
        Some(Self {
            hour,
            insertion,
            spoken_text,
        })
    }

    fn confirms(&self, order: Order) -> bool {
        self.insertion == (order.revision_edit == EditionConfirmed::Stuck)
            && self.hour >= order.key_button.arrival_ns
            && self.hour - order.key_button.arrival_ns <= VALIDITY_NS
            && !(self.insertion && self.may_be_typed(order.typed_ns))
    }

    // Tell whether an insertion may be a letter typed after a paste that brought nothing.
    fn may_be_typed(&self, typed_ns: Option<u64>) -> bool {
        let is_one_letter = self.spoken_text.as_str().chars().nth(1).is_none();
        is_one_letter && typed_ns.is_some_and(|typed| self.hour >= typed)
    }
}

fn text_for_edition(contents_value: &str, insertion: bool, is_qt: impl FnOnce() -> bool) -> &str {
    let ambiguous = if insertion {
        contents_value.ends_with(SEPARATOR_PARAGRAPH_QT)
    } else {
        contents_value.len() <= CAPACITY_TEXT && contents_value.bytes().all(|byte| byte == b' ')
    };
    if ambiguous && is_qt() {
        ""
    } else {
        contents_value
    }
}

pub(super) struct EditionText {
    orders: VecDeque<Order>,
    /// What changed, and who wrote it.
    changes: VecDeque<(Author, Change)>,
}

impl EditionText {
    pub(super) fn new_instance() -> Self {
        Self {
            orders: VecDeque::with_capacity(CAPACITY),
            changes: VecDeque::with_capacity(CAPACITY),
        }
    }

    fn save_order(&mut self, order: Order) {
        if self.orders.len() == CAPACITY {
            self.orders.pop_front();
        }
        self.orders.push_back(order);
    }

    // Note that a letter was typed after the operations that still wait for their change.
    fn note_typing(&mut self, hour: u64) {
        for order in &mut self.orders {
            order.typed_ns.get_or_insert(hour);
        }
    }

    fn save_change(&mut self, author: Author, change_event: Change) {
        if self.changes.len() == CAPACITY {
            self.changes.pop_front();
        }
        self.changes.push_back((author, change_event));
    }

    // The object that wrote is known: its changes stay, or go away.
    pub(super) fn settle_author(&mut self, writer: usize, allowed: bool) {
        self.changes
            .retain_mut(|(author, _)| author.settle(writer, allowed));
    }

    fn there_is_pairs(&self) -> bool {
        !self.orders.is_empty() && !self.changes.is_empty()
    }

    fn record(&mut self, currently: u64) -> Option<(Order, Change)> {
        self.orders
            .retain(|order| currently.saturating_sub(order.key_button.arrival_ns) <= VALIDITY_NS);
        self.changes
            .retain(|(_, change)| currently.saturating_sub(change.hour) <= VALIDITY_NS);
        let (change_event, order) = self
            .changes
            .iter()
            .enumerate()
            .filter(|(_, (author, _))| *author == Author::Known)
            .find_map(|(item_index, (_, change_event))| {
                Some((item_index, self.order_of(change_event)?))
            })?;
        drop(self.changes.drain(..change_event));
        drop(self.orders.drain(..order));
        Some((self.orders.pop_front()?, self.changes.pop_front()?.1))
    }

    // The last kind of operation explains a change, and its first key is the one that waits for it.
    fn order_of(&self, change: &Change) -> Option<usize> {
        let mut fitting = self.orders.iter().filter(|&&order| change.confirms(order));
        let kind = fitting.next_back()?.revision_edit;
        self.orders
            .iter()
            .position(|&order| order.revision_edit == kind && change.confirms(order))
    }

    pub(super) fn discard_item(&mut self) {
        self.orders.clear();
        self.changes.clear();
    }
}

impl ReaderLoop {
    pub(super) fn register_key_of_edition(&mut self, symbol: u32, current_status: u32) {
        if self.reverberation == EchoMode::No {
            return;
        }
        let Some(revision_edit) = edition_of_key(symbol, current_status) else {
            return;
        };
        // a terminal says by itself what is pasted
        let is_erasure = revision_edit == EditionConfirmed::Erasure;
        if !self.focus_allows_edition() || (!is_erasure && self.focused_terminal().is_some()) {
            return;
        }
        if let Some(key_button) = self.origin_state.claim_key_of_edition() {
            self.revision_edit.save_order(Order {
                revision_edit,
                key_button,
                typed_ns: None,
            });
        }
    }

    // Tell the operations that wait for their change that a letter comes after them.
    pub(super) fn note_typed_letter(&mut self, key: EventKeyboard) {
        let is_letter = key.character().is_some_and(|letter| !letter.is_control());
        if is_letter
            && key.current_status & MASK_CONTROL == 0
            && let Some(key) = self.origin_state.last_key()
        {
            self.revision_edit.note_typing(key.arrival_ns);
        }
    }

    // Check the focused role before copying any insertion or deletion text.
    pub(super) fn save_edition_of_the_batch(&mut self) {
        let mirror = self.live.service_ref().mirror();
        let focus = ReferenceObject {
            sender: self.bus.as_str(),
            file_path: self.file_path.as_str(),
        };
        let mut changes = self
            .verification_batch
            .displayable_with_time()
            .filter(|(event, _, _)| {
                event.change_text_without_mark_of_system().is_some()
                    && event_in_focus(mirror, focus, event)
            })
            .peekable();
        if changes.peek().is_none() || !self.focus_allows_edition() {
            return;
        }
        let is_qt = || {
            self.live
                .service_ref()
                .label_of(self.bus.as_str())
                .is_some_and(|accessible_label| accessible_label.is_qt())
        };
        let in_terminal = self.focused_terminal().is_some();
        let writers = &mut self.spoken_text.inner;
        for (event, _, hour) in changes {
            if in_terminal && !is_erased_by_key(&event) {
                continue;
            }
            if let Some(change) = Change::of_event(&event, self.indicator.nanos_de(hour), is_qt)
                && let Some(author) = writers.author(mirror, focus, event.accessible_object)
            {
                self.revision_edit.save_change(author, change);
            }
        }
    }

    pub(super) fn say_edition_confirmed(&mut self) -> Result<(), Box<dyn Error>> {
        if !self.revision_edit.there_is_pairs() || !self.settle_writers() {
            return Ok(());
        }
        if !self.focus_allows_edition() {
            self.revision_edit.discard_item();
            return Ok(());
        }
        let currently = self.indicator.now_ns();
        // what came together goes one after the other
        let mut follows = false;
        while let Some((order, change_event)) = self.revision_edit.record(currently) {
            self.discard_selection_text();
            self.phrase.clear();
            let text = EditedText {
                content: change_event.spoken_text.as_str(),
                shortened: change_event.spoken_text.trimmed(),
            };
            let language = self.voice.language();
            write_edition(&mut self.phrase, order.revision_edit, text, language)?;
            self.say_or_keep_echo(order.key_button.cause, follows)?;
            follows = true;
        }
        Ok(())
    }

    fn focus_allows_edition(&self) -> bool {
        object_of_mirror(
            self.live.service_ref(),
            self.bus.as_str(),
            self.file_path.as_str(),
        )
        .is_some_and(|object| allows_echo(object) || object.role == Role::Terminal)
    }
}

// Tell whether a terminal took away a piece of a line, and not a screen of its output.
fn is_erased_by_key(event: &AtspiEvent<'_>) -> bool {
    event.change_text_without_mark_of_system() == Some(ChangeText::Deletion)
        && event
            .text_of_value()
            .is_some_and(|text| !text.is_empty() && !text.contains('\n'))
}

fn edition_of_key(symbol: u32, current_status: u32) -> Option<EditionConfirmed> {
    let control = current_status & MASK_CONTROL != 0;
    match (symbol, control) {
        (BACKSPACE | SUPPRESS_ACTION | SUPPRESS_NUMERIC, _) => Some(EditionConfirmed::Erasure),
        (0x78 | 0x58, true) => Some(EditionConfirmed::Cutoff),
        (0x76 | 0x56, true) => Some(EditionConfirmed::Stuck),
        _ => None,
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    #[test]
    fn qt_confirms_edit_without_attributing_ambiguous_text() {
        assert_eq!(text_for_edition(" ", false, || true), "");
        assert_eq!(text_for_edition("    ", false, || true), "");
        assert_eq!(text_for_edition("inea uno\u{2029}", true, || true), "");
        assert_eq!(text_for_edition("i", true, || true), "i");
        assert_eq!(text_for_edition("i", false, || true), "i");
        assert_eq!(text_for_edition(" ", false, || false), " ");
        assert_eq!(
            text_for_edition("inea uno\u{2029}", true, || false),
            "inea uno\u{2029}"
        );
    }

    fn change(hour: u64, insertion: bool) -> Change {
        Change {
            hour,
            insertion,
            spoken_text: TextFixed::new_item(),
        }
    }

    // Two unknown objects write at once: a password never lends its text to the other one.
    #[test]
    fn only_the_text_of_the_allowed_writer_is_said() {
        let mut edits = EditionText::new_instance();
        edits.save_order(Order {
            revision_edit: EditionConfirmed::Stuck,
            key_button: Key {
                cause: 5,
                arrival_ns: 1,
                answered: false,
            },
            typed_ns: None,
        });
        for (writer, text) in [(0, "secreto"), (1, "público")] {
            let mut change = change(2, true);
            change.spoken_text.write_str(text).unwrap();
            edits.save_change(Author::Unknown(writer), change);
        }
        assert!(edits.record(3).is_none());
        edits.settle_author(1, true);
        edits.settle_author(0, false);
        let said = edits.record(3).map(|(_, change)| change.spoken_text);
        assert_eq!(said.as_ref().map(TextFixed::as_str), Some("público"));
        assert!(edits.changes.is_empty());
    }

    #[test]
    fn prior_deletion_does_not_confirm_next_delete() {
        let mut revision_edit = EditionText::new_instance();
        revision_edit.save_change(Author::Known, change(4, false));
        revision_edit.save_order(Order {
            revision_edit: EditionConfirmed::Erasure,
            key_button: Key {
                cause: 5,
                arrival_ns: 5,
                answered: false,
            },
            typed_ns: None,
        });
        assert!(revision_edit.record(6).is_none());
        revision_edit.save_change(Author::Known, change(6, false));
        assert_eq!(
            revision_edit
                .record(7)
                .map(|(order, _)| order.key_button.cause),
            Some(5)
        );
    }

    // Two letters that are deleted quickly are both said, each one with its key.
    #[test]
    fn two_quick_deletions_are_both_confirmed() {
        let mut edits = EditionText::new_instance();
        for (cause, arrival_ns) in [(5, 1), (6, 2)] {
            edits.save_order(Order {
                revision_edit: EditionConfirmed::Erasure,
                key_button: Key {
                    cause,
                    arrival_ns,
                    answered: false,
                },
                typed_ns: None,
            });
        }
        edits.save_change(Author::Known, change(3, false));
        edits.save_change(Author::Known, change(4, false));
        let mut next = || {
            edits
                .record(5)
                .map(|(order, change)| (order.key_button.cause, change.hour))
        };
        assert_eq!([next(), next(), next()], [Some((5, 3)), Some((6, 4)), None]);
    }

    #[test]
    fn paste_does_not_confirm_selection_deletion() {
        let mut revision_edit = EditionText::new_instance();
        revision_edit.save_order(Order {
            revision_edit: EditionConfirmed::Stuck,
            key_button: Key {
                cause: 5,
                arrival_ns: 1,
                answered: false,
            },
            typed_ns: None,
        });
        revision_edit.save_change(Author::Known, change(2, false));
        assert!(revision_edit.record(2).is_none());
        revision_edit.save_change(Author::Known, change(3, true));
        assert_eq!(
            revision_edit
                .record(3)
                .map(|(_, change_event)| change_event.hour),
            Some(3)
        );
    }

    // An empty clipboard pastes nothing, and the next letter is only a letter.
    #[test]
    fn a_letter_typed_later_is_not_what_was_pasted() {
        for (text, hour, expected) in [("x", 30, false), ("x", 10, true), ("hello", 30, true)] {
            let mut edits = EditionText::new_instance();
            edits.save_order(Order {
                revision_edit: EditionConfirmed::Stuck,
                key_button: Key {
                    cause: 5,
                    arrival_ns: 1,
                    answered: false,
                },
                typed_ns: None,
            });
            edits.note_typing(20);
            let mut inserted = change(hour, true);
            inserted.spoken_text.clear();
            inserted.spoken_text.write_str(text).unwrap();
            edits.save_change(Author::Known, inserted);
            assert_eq!(edits.record(40).is_some(), expected, "{text} {hour}");
        }
    }
}
