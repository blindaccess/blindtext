//! What the events say of an object while its application is being asked about it.
//!
//! An event and an answer may come through different connections, and the loop reads the events
//! first, so an answer that was given before a change could undo it. Whatever changes later has
//! an event of its own: what an event said after the question is always newer than the answer.

use domain::{Role, State};

use super::apply::states_of_change;
use super::change::{Change, ObjectText};
use super::departures::Departures;
use super::item_set::Mirror;
use super::table::Slot;
use crate::option_flags;

/// The number of a question, which tells its answer from those of the others in flight.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Question(u64);

/// What a page that loads again leaves old.
const OF_A_PAGE: u16 = option_flags::OBSOLETE_ATTRIBUTES
    | option_flags::OBSOLETE_CHILDREN
    | option_flags::OBSOLETE_NAME
    | option_flags::OBSOLETE_DESCRIPTION
    | option_flags::OBSOLETE_RELATIONS;

/// What the events have said of an object: first since the last question, and then before it.
#[derive(Clone, Copy, Debug)]
pub(super) struct LateChanges {
    /// The states that they have set or cleared.
    states: [u64; 2],
    /// The data that they brought, as the flags of its object. The role is there when they only
    /// told that it is another one, and the index when the object went to another parent.
    data: [u16; 2],
    /// Whether some events were lost, which may have told another role.
    lost: [bool; 2],
    /// The role, if it already has an answer, although it is an old one.
    pub(super) answered: u16,
    /// The first question since the object took its path, and the last one.
    first: Question,
    last: Question,
    /// The last question of when its role was another one, so that it may have been private.
    private_at: Question,
    /// The order of the siblings when the last question was sent.
    order: u64,
}

/// Which question an answer belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Asked {
    /// The last one about its object.
    Last,
    /// An earlier one, so it is older than anything that an event has said.
    Before,
    /// One from before the object took its path, so the answer may be about another object.
    Stranger,
}

impl LateChanges {
    pub(super) const NONE: Self = Self {
        states: [0; 2],
        data: [0; 2],
        lost: [false; 2],
        answered: 0,
        first: Question(0),
        last: Question(0),
        private_at: Question(0),
        order: 0,
    };

    // Start a question. The answers to the others still have to respect what was said until now.
    const fn expect(&mut self, question: Question, order: u64) {
        self.states = [0, self.states[0] | self.states[1]];
        self.data = [0, self.data[0] | self.data[1]];
        self.lost = [false, self.lost[0] | self.lost[1]];
        self.answered = 0;
        if self.first.0 == 0 {
            self.first = question;
        }
        self.last = question;
        self.order = order;
    }

    // Tell whether an answer belongs to the last question.
    pub(super) fn asked(&self, question: Question) -> Asked {
        if self.last == question {
            Asked::Last
        } else if self.first.0 == 0 || question.0 < self.first.0 {
            Asked::Stranger
        } else {
            Asked::Before
        }
    }

    // Note what a change has just said, and whether it left the data without a value.
    pub(super) fn note(&mut self, change: Change<'_>, is_old: bool) {
        if change == Change::Role {
            self.note_private();
        }
        self.states[0] |= states_of(change);
        let data = match change {
            Change::Parent(_) => option_flags::OBSOLETE_PARENT,
            Change::Role => option_flags::OBSOLETE_ROLE,
            Change::Text { field, .. } => match field {
                ObjectText::Name => option_flags::OBSOLETE_NAME,
                ObjectText::Description => option_flags::OBSOLETE_DESCRIPTION,
            },
            Change::Children { .. } => option_flags::OBSOLETE_CHILDREN,
            // the page before may still answer, and what it says has to be asked again
            Change::Old(old) => return self.note_data(old & OF_A_PAGE),
            _ => 0,
        };
        // Any other data without a value takes the answer that comes: it is better than nothing.
        let kept = if is_old {
            option_flags::OBSOLETE_ROLE
                | option_flags::OBSOLETE_CHILDREN
                | option_flags::OBSOLETE_ATTRIBUTES
        } else {
            u16::MAX
        };
        self.note_data(data & kept);
    }

    // Note that an answer to an earlier question must not write some data.
    pub(super) const fn note_data(&mut self, data: u16) {
        self.data[0] |= data;
    }

    // Note that the object has, had or may have a private role.
    pub(super) const fn note_private(&mut self) {
        self.private_at = self.last;
    }

    // Note that the cache gave all the states.
    pub(super) const fn note_states(&mut self) {
        self.states[0] = u64::MAX;
    }

    // Note that some events of the object did not come. One of them may have told a private role, and the
    // next answer about the role does not say what it was meanwhile.
    pub(super) const fn note_loss(&mut self) {
        self.lost[0] = true;
        self.note_private();
    }

    // Take the states of an answer, except those that an event has changed. The event that took the
    // focus away may be among the lost ones.
    pub(super) const fn merge_states(&self, asked: Asked, answered: u64, current: u64) -> u64 {
        let changed = match asked {
            Asked::Last => self.states[0],
            Asked::Before => self.states[0] | self.states[1],
            Asked::Stranger => u64::MAX,
        };
        let changed = if self.is_lost(asked) {
            changed | 1 << State::Focused as u8
        } else {
            changed
        };
        (answered & !changed) | (current & changed)
    }

    // The data of which an event has said something newer than the answer. The event of another
    // role may be among the lost ones, and without the right role a password could be read. The one of
    // other attributes too, and an old answer could silence a live region. The rest is asked again.
    pub(super) const fn newer_data(&self, asked: Asked) -> u16 {
        let data = match asked {
            Asked::Last => self.data[0],
            Asked::Before => self.data[0] | self.data[1],
            Asked::Stranger => u16::MAX,
        };
        if self.is_lost(asked) {
            data | option_flags::ALL_OBSOLETE
        } else {
            data
        }
    }

    // Whether some events were lost after a question.
    const fn is_lost(&self, asked: Asked) -> bool {
        match asked {
            Asked::Last => self.lost[0],
            Asked::Before => self.lost[0] || self.lost[1],
            Asked::Stranger => true,
        }
    }

    // The order of the siblings when the question was sent, or the oldest if nobody knows it.
    pub(super) const fn order(&self, asked: Asked) -> u64 {
        match asked {
            Asked::Last => self.order,
            Asked::Before | Asked::Stranger => 0,
        }
    }
}

// The states that a change sets or clears.
fn states_of(change: Change<'_>) -> u64 {
    match change {
        Change::State {
            state: Some(state),
            is_active,
        } => states_of_change(state, is_active),
        Change::Destroyed => states_of_change(State::Obsolete as u32, true),
        _ => 0,
    }
}

impl Mirror {
    /// Gives a number to the questions that are about to be sent together.
    pub const fn new_question(&mut self) -> Question {
        Question(self.shared_value.departures.new_question())
    }

    /// Tells whether an object must not be read although the answer to a question gave it a public
    /// role: it is gone, its role is another one now, or it may be.
    #[must_use]
    pub fn may_be_protected(&self, question: Question, bus: &str, path: &str) -> bool {
        self.slot_of(bus, path)
            .is_none_or(|slot| slot.has(option_flags::DEFUNCT) || is_private_since(slot, question))
    }

    /// Tells whether an object may have had a private role since a question about it, although it is
    /// public again. One that is gone, as a notice that has closed, keeps the role that it had.
    #[must_use]
    pub fn took_private_role(&self, question: Question, bus: &str, path: &str) -> bool {
        let slot = self.slot_of(bus, path);
        let is_same = slot.is_some_and(|slot| slot.late.asked(question) != Asked::Stranger);
        slot.is_some_and(|slot| {
            is_private_since(slot, question) || slot.late.private_at.0 >= question.0
        }) || !is_same
            && self
                .shared_value
                .departures
                .was_private(question.0, bus, path)
    }

    /// The role of an object, if the last thing that was known of it still holds.
    #[must_use]
    pub fn current_role(&self, bus: &str, path: &str) -> Option<Role> {
        self.slot_of(bus, path)
            .filter(|slot| !slot.has(option_flags::OBSOLETE_ROLE))
            .map(|slot| Role::from_value(slot.role))
    }

    /// Tells whether nobody can trust the states of an object until it answers again.
    #[must_use]
    pub fn doubts_states(&self, bus: &str, path: &str) -> bool {
        self.slot_of(bus, path)
            .is_none_or(|slot| slot.has(option_flags::OBSOLETE_STATES))
    }

    pub(super) fn slot_of(&self, bus: &str, path: &str) -> Option<&Slot> {
        let (_, table, position) = self.locate(self.id_of(bus, path)?)?;
        table.slot_index(position)
    }

    /// Starts to note what the events say of an object, right before asking about it.
    pub fn expect_answers(&mut self, question: Question, bus: &str, path: &str) {
        let Some((table, shared)) = self
            .application_layer(bus)
            .and_then(|application| self.table_and_shared(application))
        else {
            return;
        };
        let order = table.order_clock;
        if let Ok((position, _)) = table.get_or_create(path, None, shared)
            && let Some(slot) = table.slot_mut(position)
        {
            slot.late.expect(question, order);
        }
    }
}

// The last question of when an object that goes away was private, or may have been.
pub(super) fn private_until(slot: &Slot, departures: &Departures) -> Option<u64> {
    let is_private = if slot.has(option_flags::OBSOLETE_ROLE) {
        slot.late.newer_data(Asked::Before) & option_flags::OBSOLETE_ROLE != 0
    } else {
        Role::from_value(slot.role).is_private()
    };
    if is_private {
        return Some(departures.last_question());
    }
    Some(slot.late.private_at.0).filter(|until| *until != 0)
}

// Tell whether the role of an object is private, or may be since a question.
fn is_private_since(slot: &Slot, question: Question) -> bool {
    if slot.has(option_flags::OBSOLETE_ROLE) {
        let newer = slot.late.newer_data(slot.late.asked(question));
        newer & option_flags::OBSOLETE_ROLE != 0
    } else {
        Role::from_value(slot.role).is_private()
    }
}

#[cfg(test)]
mod tests {
    use domain::{ReferenceObject, StateSet};

    use super::*;
    use crate::ChangeNotice;
    use crate::LimitsMirror;
    use crate::attributes::add_attribute;

    const BUS: &str = ":1.7";

    // Tell the mirror that an object of the application has changed.
    fn apply(mirror: &mut Mirror, path: &str, change: Change<'_>) {
        let object = ReferenceObject { sender: BUS, path };
        mirror.apply(&ChangeNotice { object, change });
    }

    /// When the attributes changed: before the first card of the object, after it, or without notice.
    #[derive(Clone, Copy, PartialEq)]
    enum Moment {
        BeforeCard,
        AfterCard,
        Lost,
    }

    fn change_attributes(mirror: &mut Mirror, change: Moment) {
        if change == Moment::Lost {
            mirror.invalidate_per_loss(Some(BUS));
            return;
        }
        apply(
            mirror,
            "/text",
            Change::Old(option_flags::OBSOLETE_ATTRIBUTES),
        );
    }

    // A paragraph becomes a live region while the answer about its old attributes is on its way.
    #[test]
    fn old_attributes_do_not_take_the_place_of_the_new_ones() {
        let bundle = |name| {
            let mut bundle = Vec::new();
            assert!(add_attribute(&mut bundle, name, "polite"));
            bundle
        };
        let changes = [Moment::BeforeCard, Moment::AfterCard, Moment::Lost];
        let cases = changes.map(|change| [(change, true), (change, false)]);
        for (change, old_goes_first) in cases.into_iter().flatten() {
            let mut mirror = Mirror::new(LimitsMirror::default()).unwrap();
            mirror.register_application(BUS).unwrap();
            let ask = |mirror: &mut Mirror| {
                let question = mirror.new_question();
                mirror.expect_answers(question, BUS, "/text");
                question
            };
            let old = ask(&mut mirror);
            if change == Moment::BeforeCard {
                change_attributes(&mut mirror, change);
            }
            let mut text = mirror.edit(BUS, "/text").unwrap().of_question(old);
            text.index_card("", "", 0, Some((BUS, "/page")));
            text.role(domain::Role::Paragraph.number());
            text.states(StateSet::default());
            text.interfaces(crate::interfaces::Interfaces::default());
            if change != Moment::BeforeCard {
                change_attributes(&mut mirror, change);
            }
            let new = ask(&mut mirror);
            let mut answers = [(old, bundle("display")), (new, bundle("live"))];
            if !old_goes_first {
                answers.reverse();
            }
            for (question, bundle) in answers {
                let mut text = mirror.edit(BUS, "/text").unwrap().of_question(question);
                text.attributes(&bundle);
                let id = mirror.id_of(BUS, "/text").unwrap();
                let view = mirror.accessible_object(id).unwrap();
                let is_old = view.obsolete(option_flags::OBSOLETE_ATTRIBUTES);
                // only the answer to the last question is the last word
                assert_eq!(is_old, old_goes_first && question == old);
            }
            let id = mirror.id_of(BUS, "/text").unwrap();
            let attributes = mirror.attributes(id).unwrap();
            assert_eq!(attributes.retrieve_value("live"), Some("polite"));
        }
    }

    // Without room for its new parent, an object keeps its place and asks for the parent later.
    #[test]
    fn a_parent_that_does_not_fit_leaves_its_child() {
        let mut mirror = Mirror::new(LimitsMirror {
            applications: 1,
            objects_per_application: 2,
            bytes_arena: 4,
        })
        .unwrap();
        mirror.register_application(BUS).unwrap();
        let mut card = mirror.edit(BUS, "/a").unwrap();
        card.property(crate::Property::Parent(Some((":1.9", "/elsewhere"))));
        let child = mirror.id_of(BUS, "/a").unwrap();
        let known = mirror.slot_of(BUS, "/a").unwrap();
        assert!(!known.has(option_flags::OBSOLETE_PARENT));
        let parent = ReferenceObject {
            sender: BUS,
            path: "/bb",
        };
        apply(&mut mirror, "/a", Change::Parent(Some(parent)));
        assert_eq!(mirror.id_of(BUS, "/a"), Some(child));
        assert_eq!(mirror.id_of(BUS, "/bb"), None);
        let slot = mirror.slot_of(BUS, "/a").unwrap();
        assert!(slot.has(option_flags::OBSOLETE_PARENT));
    }

    // A role that changes after its question is known, also for an object without a card.
    #[test]
    fn a_role_that_changes_after_its_question_is_noted() {
        let mut mirror = Mirror::new(LimitsMirror::default()).unwrap();
        mirror.register_application(BUS).unwrap();
        let question = mirror.new_question();
        assert!(mirror.may_be_protected(question, BUS, "/field"));
        mirror.expect_answers(question, BUS, "/field");
        let name = Change::Text {
            field: ObjectText::Name,
            text: None,
        };
        for (change, changed) in [(name, false), (Change::Role, true)] {
            apply(&mut mirror, "/field", change);
            assert_eq!(mirror.may_be_protected(question, BUS, "/field"), changed);
        }
        // a later question starts again, but the first one still knows about the change
        let later = mirror.new_question();
        mirror.expect_answers(later, BUS, "/field");
        assert!(!mirror.may_be_protected(later, BUS, "/field"));
        assert!(mirror.may_be_protected(question, BUS, "/field"));
    }

    // Firefox gave the states of a page before it finished loading, and they came after that.
    #[test]
    fn a_page_that_ends_loading_is_not_stale_any_more() {
        let loading = [State::Busy, State::Stale, State::Visible]
            .iter()
            .fold(0, |bits, state| bits | 1 << *state as u32);
        let mut mirror = Mirror::new(LimitsMirror::default()).unwrap();
        mirror.register_application(BUS).unwrap();
        let mut page = mirror.edit(BUS, "/page").unwrap();
        page.index_card("", "", 0, Some((BUS, "/window")));
        page.role(domain::Role::DocumentWeb.number());
        page.states(StateSet::from_bits(loading));
        page.interfaces(crate::interfaces::Interfaces::default());
        let question = mirror.new_question();
        mirror.expect_answers(question, BUS, "/page");
        let loaded = Change::State {
            state: Some(State::Busy as u32),
            is_active: false,
        };
        apply(&mut mirror, "/page", loaded);
        let late = StateSet::from_bits(loading);
        mirror
            .edit(BUS, "/page")
            .unwrap()
            .of_question(question)
            .states(late);
        let id = mirror.id_of(BUS, "/page").unwrap();
        let states = mirror.accessible_object(id).unwrap().states;
        assert!(domain::object_current(states));
        assert!(states.includes(State::Visible) && !states.includes(State::Busy));
    }

    // The event that took the focus away may be among those that were lost.
    #[test]
    fn a_focus_from_before_a_loss_is_not_trusted() {
        let mut mirror = Mirror::new(LimitsMirror::default()).unwrap();
        mirror.register_application(BUS).unwrap();
        let focused = StateSet::from_bits(1 << State::Focused as u8 | 1 << State::Visible as u8);
        let ask = |mirror: &mut Mirror| {
            let question = mirror.new_question();
            mirror.expect_answers(question, BUS, "/field");
            question
        };
        let before = ask(&mut mirror);
        mirror.invalidate_per_loss(Some(BUS));
        for (question, holds) in [(before, false), (ask(&mut mirror), true)] {
            let field = mirror.edit(BUS, "/field").unwrap();
            let states = field.of_question(question).states(focused);
            assert_eq!(states.includes(State::Focused), holds);
            assert!(states.includes(State::Visible));
            assert_eq!(mirror.doubts_states(BUS, "/field"), !holds);
            assert_eq!(mirror.plan_query(BUS, "/field", false).states, !holds);
        }
    }

    // A box was checked among the events that were lost. The answer from before does not uncheck it, in
    // whichever order both come.
    #[test]
    fn a_state_confirmed_after_a_loss_is_kept() {
        let checked = StateSet::from_bits(1 << State::Marked as u8 | 1 << State::Visible as u8);
        let unchecked = StateSet::from_bits(1 << State::Visible as u8);
        for old_is_last in [true, false] {
            let mut mirror = Mirror::new(LimitsMirror::default()).unwrap();
            mirror.register_application(BUS).unwrap();
            let before = mirror.new_question();
            mirror.expect_answers(before, BUS, "/box");
            mirror.invalidate_per_loss(Some(BUS));
            let after = mirror.new_question();
            mirror.expect_answers(after, BUS, "/box");
            let mut answers = [(before, unchecked), (after, checked)];
            if old_is_last {
                answers.reverse();
            }
            let held = answers.map(|(question, states)| {
                let object = mirror.edit(BUS, "/box").unwrap();
                object.of_question(question).states(states)
            });
            assert_eq!(held[1], checked);
            assert!(!mirror.plan_query(BUS, "/box", false).states);
        }
    }

    // The label of a field changed among the events that were lost. The answer from before the loss still has
    // the old one, and it is the last word in neither order.
    #[test]
    fn a_label_from_before_a_loss_is_asked_again() {
        for old_goes_first in [true, false] {
            let mut mirror = Mirror::new(LimitsMirror::default()).unwrap();
            mirror.register_application(BUS).unwrap();
            let ask = |mirror: &mut Mirror| {
                let question = mirror.new_question();
                mirror.expect_answers(question, BUS, "/field");
                question
            };
            let before = ask(&mut mirror);
            mirror.invalidate_per_loss(Some(BUS));
            let later = ask(&mut mirror);
            let mut answers = [(before, b"old".as_slice(), 1), (later, b"new", 2)];
            if !old_goes_first {
                answers.reverse();
            }
            for (index, (question, relations, place)) in answers.into_iter().enumerate() {
                let mut field = mirror.edit(BUS, "/field").unwrap().of_question(question);
                field.relations(relations);
                field.interfaces(crate::interfaces::Interfaces::default());
                field.item_index(place);
                let is_known = question == later || index == 1;
                let slot = mirror.slot_of(BUS, "/field").unwrap();
                for data in [
                    option_flags::OBSOLETE_RELATIONS,
                    option_flags::OBSOLETE_INTERFACES,
                    option_flags::OBSOLETE_INDEX,
                ] {
                    assert_eq!(!slot.has(data), is_known, "{old_goes_first} {data}");
                }
            }
            let slot = mirror.slot_of(BUS, "/field").unwrap();
            assert_eq!(slot.item_index, 2);
        }
    }

    // Between two losses the object was a password, and only the answers about its role may say so. What was
    // asked before can be of that moment, and what is asked later cannot.
    #[test]
    fn a_role_that_was_private_between_two_losses_is_remembered() {
        use domain::Role;
        for middle in [Some(Role::FieldOfPassword), None] {
            let mut mirror = Mirror::new(LimitsMirror::default()).unwrap();
            mirror.register_application(BUS).unwrap();
            let ask = |mirror: &mut Mirror, role: Role| {
                let question = mirror.new_question();
                mirror.expect_answers(question, BUS, "/label");
                let mut label = mirror.edit(BUS, "/label").unwrap().of_question(question);
                label.role(role.number());
                question
            };
            ask(&mut mirror, Role::Caption);
            let before = ask(&mut mirror, Role::Caption);
            assert!(!mirror.took_private_role(before, BUS, "/label"));
            for role in middle.into_iter().chain([Role::Caption]) {
                mirror.invalidate_per_loss(Some(BUS));
                ask(&mut mirror, role);
            }
            assert!(!mirror.may_be_protected(before, BUS, "/label"));
            assert!(
                mirror.took_private_role(before, BUS, "/label"),
                "{middle:?}"
            );
            let later = ask(&mut mirror, Role::Caption);
            assert!(
                !mirror.took_private_role(later, BUS, "/label"),
                "{middle:?}"
            );
        }
    }

    // After four thousand million questions, a public object is public and an old question keeps its answer.
    #[test]
    fn the_numbers_of_the_questions_do_not_go_round() {
        use domain::Role;
        let mut mirror = Mirror::new(LimitsMirror::default()).unwrap();
        mirror.register_application(BUS).unwrap();
        mirror
            .shared_value
            .departures
            .skip_to(u64::from(u32::MAX) - 40);
        let before = mirror.new_question();
        let mut page = mirror.edit(BUS, "/page").unwrap();
        page.index_card("", "", 0, None);
        // many passwords go away, so the first ones are forgotten
        for number in 0..40 {
            let path = format!("/secret/{number}");
            let question = mirror.new_question();
            mirror.expect_answers(question, BUS, &path);
            let mut secret = mirror.edit(BUS, &path).unwrap().of_question(question);
            secret.role(Role::FieldOfPassword.number());
            secret.index_card("", "", 0, Some((BUS, "/page")));
            let object = ReferenceObject {
                sender: BUS,
                path: &path,
            };
            let leaves = Change::Children {
                adds: Some(false),
                child: Some(object),
                index: 0,
            };
            apply(&mut mirror, "/page", leaves);
            assert!(mirror.id_of(BUS, &path).is_none());
        }
        for _ in 0..3 {
            let later = mirror.new_question();
            mirror.expect_answers(later, BUS, "/label");
            let mut label = mirror.edit(BUS, "/label").unwrap().of_question(later);
            label.role(Role::Caption.number());
            assert!(!mirror.took_private_role(later, BUS, "/label"));
            assert!(!mirror.took_private_role(later, BUS, "/gone"));
        }
        assert!(mirror.took_private_role(before, BUS, "/secret/0"));
    }

    // A role that an answer gives as private is remembered too, without any loss.
    #[test]
    fn an_answer_with_a_private_role_is_remembered() {
        let mut mirror = Mirror::new(LimitsMirror::default()).unwrap();
        mirror.register_application(BUS).unwrap();
        let mut questions = Vec::new();
        for role in [
            domain::Role::Caption,
            domain::Role::FieldOfPassword,
            domain::Role::Caption,
        ] {
            let question = mirror.new_question();
            mirror.expect_answers(question, BUS, "/label");
            let mut label = mirror.edit(BUS, "/label").unwrap().of_question(question);
            label.role(role.number());
            label.index_card("Label", "", 0, Some((BUS, "/window")));
            questions.push(question);
        }
        assert!(mirror.took_private_role(questions[0], BUS, "/label"));
    }

    // The event of another role may be among those that were lost.
    #[test]
    fn a_loss_leaves_the_role_in_doubt_until_it_is_asked_again() {
        let mut mirror = Mirror::new(LimitsMirror::default()).unwrap();
        mirror.register_application(BUS).unwrap();
        let question = mirror.new_question();
        mirror.expect_answers(question, BUS, "/field");
        mirror.invalidate_per_loss(Some(":1.8"));
        assert!(!mirror.may_be_protected(question, BUS, "/field"));
        mirror.invalidate_per_loss(Some(BUS));
        assert!(mirror.may_be_protected(question, BUS, "/field"));
        // the answer to the question from before the loss leaves the role to be asked again
        let role = domain::Role::Paragraph.number();
        let mut field = mirror.edit(BUS, "/field").unwrap().of_question(question);
        field.role(role);
        assert!(mirror.plan_query(BUS, "/field", false).role);
        let later = mirror.new_question();
        mirror.expect_answers(later, BUS, "/field");
        assert!(!mirror.may_be_protected(later, BUS, "/field"));
        let mut field = mirror.edit(BUS, "/field").unwrap().of_question(later);
        field.role(role);
        field.index_card("", "", 0, Some((BUS, "/window")));
        field.states(StateSet::default());
        field.interfaces(crate::interfaces::Interfaces::default());
        assert!(!mirror.plan_query(BUS, "/field", false).role);
    }
}
