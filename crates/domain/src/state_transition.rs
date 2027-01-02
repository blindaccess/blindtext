//! What to say when a state of the focused object changes (f17.004 to f17.044).
//!
//! The decision is pure: it receives what has already been said about the object, what the mirror
//! knows now and the state that changed, and returns the item to say, or nothing. The rules for
//! which states are said are those of focusing (`presentation_order`): they are not repeated here.
//! The texts come from `messages`.

use crate::presentation_order::{allows_say_state, contradicts_itself, says_per_absence};
use crate::{PresentationData, Role, State, StateSet};

/// Says whether the object is still alive and up to date: an `Obsolete` or
/// `Stale` object is no longer announced, neither when focused nor when its states
/// change.
#[must_use]
pub const fn object_current(states: StateSet) -> bool {
    !states.includes(State::Obsolete) && !states.includes(State::Stale)
}

/// What is said when the focused object changes its state `changed`, or `None` if nothing is said.
///
/// `declared_value` is the set the last announcement was built with; `current_states`, the mirror's current one.
/// Nothing is said if the object is not current or has lost focus, nor if the state is left as
/// already said. When it is turned on, the state is said, and its text is decided by `messages`
/// (internal states have none). When it is turned off, it is considered whether a phrase for
/// absence applies, or an opposite state not yet announced.
#[must_use]
pub fn decide_change_state(
    role: Role,
    declared_value: StateSet,
    current_states: StateSet,
    changed: State,
) -> Option<PresentationData<'static>> {
    if !object_current(current_states) || !current_states.includes(State::Focused) {
        return None;
    }
    // Swing mirrors the check mark in the selection bit.
    if role == Role::CheckboxOfVerification && changed == State::Picked {
        return None;
    }
    let is_present = current_states.includes(changed);
    if declared_value.includes(changed) == is_present {
        return None;
    }
    if is_present {
        return (allows_say_state(current_states, changed)
            && !contradicts_itself(current_states, changed))
        .then_some(PresentationData::State(changed));
    }
    phrase_to_the_be_removed(role, declared_value, current_states, changed)
}

/// The opposite phrase of a state that was turned off, if it has one.
fn phrase_to_the_be_removed(
    role: Role,
    declared_value: StateSet,
    current_states: StateSet,
    changed: State,
) -> Option<PresentationData<'static>> {
    match changed {
        State::Marked | State::Picked | State::Pressed => {
            says_per_absence(role, current_states, changed)
                .then_some(PresentationData::StateAbsent(changed))
        }
        State::Indeterminate => mark_that_stays(role, declared_value, current_states),
        // it said both ends and only now tells how it is
        State::ExpandedState | State::Collapsed if contradicts_itself(declared_value, changed) => {
            [State::ExpandedState, State::Collapsed]
                .into_iter()
                .find(|end| current_states.includes(*end))
                // with none of them a branch is closed, and the loss of its open end tells it
                .or((changed == State::ExpandedState).then_some(State::Collapsed))
                .filter(|end| allows_say_state(current_states, *end))
                .map(PresentationData::State)
        }
        // without its own state nothing is expanded, so losing the opposite one says nothing
        State::ExpandedState => opposite(current_states, State::Collapsed),
        State::OnlyReading
            if declared_value.includes(State::Editable)
                && current_states.includes(State::Editable) =>
        {
            Some(PresentationData::State(State::Editable))
        }
        _ => None,
    }
}

/// The mark of an object that is no longer partly marked, unless the mark changed too and tells it.
fn mark_that_stays(
    role: Role,
    declared_value: StateSet,
    current_states: StateSet,
) -> Option<PresentationData<'static>> {
    let is_marked = current_states.includes(State::Marked);
    if is_marked != declared_value.includes(State::Marked) {
        return None;
    }
    if is_marked {
        return Some(PresentationData::State(State::Marked));
    }
    says_per_absence(role, current_states, State::Marked)
        .then_some(PresentationData::StateAbsent(State::Marked))
}

/// The opposite state of a pair, if it is not set (if it is, its own event says it) and it can be
/// said.
fn opposite(current_states: StateSet, other_item: State) -> Option<PresentationData<'static>> {
    (!current_states.includes(other_item) && allows_say_state(current_states, other_item))
        .then_some(PresentationData::State(other_item))
}

/// The set of what has been said after handling the state `changed`: a copy of `current_states` with
/// only that bit. Losing the expanded state already says the opposite one, which may come later.
#[must_use]
pub fn remember_state(
    declared_value: StateSet,
    current_states: StateSet,
    changed: State,
) -> StateSet {
    let mut recalled_state = declared_value;
    if current_states.includes(changed) {
        recalled_state.insert_item(changed);
        // a branch that opens again leaves the end that was only told by the loss of the other state
        if changed == State::ExpandedState && !current_states.includes(State::Collapsed) {
            recalled_state.remove_from(State::Collapsed);
        }
    } else {
        recalled_state.remove_from(changed);
        // a branch that only loses the mark of its closed end is still closed, and that was said
        let is_still_closed = changed == State::Collapsed
            && !current_states.includes(State::ExpandedState)
            && current_states.includes(State::Expandable);
        if is_still_closed && declared_value.includes(changed) {
            recalled_state.insert_item(State::Collapsed);
        }
        if changed == State::ExpandedState && declared_value.includes(changed) {
            recalled_state.insert_item(State::Collapsed);
        }
    }
    recalled_state
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::*;
    use crate::{AccessibleObject, Attributes, ObjectId, sort_presentation};

    fn item_set(states: &[State]) -> StateSet {
        let mut item_set = StateSet::default();
        for current_status in states {
            item_set.insert_item(*current_status);
        }
        item_set
    }

    /// The set for a focused and enabled object, with `more`.
    fn focused(more: &[State]) -> StateSet {
        let mut item_set = item_set(more);
        item_set.insert_item(State::Focused);
        item_set.insert_item(State::Sensitive);
        item_set
    }

    fn say(
        role: Role,
        declared_value: &[State],
        current_states: &[State],
        changed: State,
    ) -> Option<PresentationData<'static>> {
        decide_change_state(
            role,
            focused(declared_value),
            focused(current_states),
            changed,
        )
    }

    #[test]
    fn toggling_checkbox_announces_checked_and_unchecked() {
        let checkbox = Role::CheckboxOfVerification;
        // Selection changes must not repeat the checkbox state.
        assert_eq!(
            say(
                checkbox,
                &[],
                &[State::Marked, State::Picked],
                State::Picked
            ),
            None
        );
        assert_eq!(
            say(
                checkbox,
                &[State::Marked, State::Picked],
                &[],
                State::Picked
            ),
            None
        );
        assert_eq!(
            say(checkbox, &[], &[State::Marked], State::Marked),
            Some(PresentationData::State(State::Marked))
        );
        assert_eq!(
            say(checkbox, &[State::Marked], &[], State::Marked),
            Some(PresentationData::StateAbsent(State::Marked))
        );
    }

    #[test]
    fn ordinary_button_losing_checked_state_does_not_say_unchecked() {
        assert_eq!(
            say(Role::ControlButton, &[State::Marked], &[], State::Marked),
            None
        );
    }

    // A pressed button is not said to be unchecked too, and nothing is expanded until it says so.
    #[test]
    fn a_state_is_not_said_from_the_lack_of_another() {
        let toggle = Role::ButtonOfToggle;
        let pressed = [State::Pressed];
        assert_eq!(
            say(toggle, &[], &pressed, State::Pressed),
            Some(PresentationData::State(State::Pressed))
        );
        assert_eq!(say(toggle, &[State::Marked], &pressed, State::Marked), None);
        let tree = Role::ElementOfTree;
        let (open, closed) = ([State::Expandable], [State::Expandable, State::Collapsed]);
        assert_eq!(say(tree, &closed, &open, State::Collapsed), None);
        let expanded = [State::Expandable, State::ExpandedState];
        assert_eq!(
            say(tree, &open, &expanded, State::ExpandedState),
            Some(PresentationData::State(State::ExpandedState))
        );
    }

    #[test]
    fn verifiable_state_extends_mark_to_roles_that_do_not_promise_it() {
        let menu = Role::ElementOfMenu;
        assert_eq!(say(menu, &[State::Marked], &[], State::Marked), None);
        assert_eq!(
            say(
                menu,
                &[State::Marked, State::Verifiable],
                &[State::Verifiable],
                State::Marked
            ),
            Some(PresentationData::StateAbsent(State::Marked))
        );
    }

    #[test]
    fn expand_and_collapse_speak_one_phrase_in_either_order() {
        let tree = Role::ElementOfTree;
        let collapsed = [State::Expandable, State::Collapsed];
        let enlarged = [State::Expandable, State::ExpandedState];
        // The expanded event arrives first, and then the collapsed one that is removed
        assert_eq!(
            say(tree, &collapsed, &enlarged, State::ExpandedState),
            Some(PresentationData::State(State::ExpandedState))
        );
        assert_eq!(say(tree, &collapsed, &enlarged, State::Collapsed), None);
        // And the other way round, and the same when collapsing
        assert_eq!(
            say(tree, &enlarged, &collapsed, State::Collapsed),
            Some(PresentationData::State(State::Collapsed))
        );
        assert_eq!(say(tree, &enlarged, &collapsed, State::ExpandedState), None);
    }

    // The two events of a branch that closes may come in different batches, and it closes only once.
    #[test]
    fn a_branch_that_closes_in_two_batches_says_it_once() {
        let tree = Role::ElementOfTree;
        let states = |more: &[State]| {
            let mut all = vec![State::Focused, State::Expandable];
            all.extend(more);
            item_set(&all)
        };
        let (open, between, closed) = (
            states(&[State::ExpandedState]),
            states(&[]),
            states(&[State::Collapsed]),
        );
        let mut said = open;
        let mut phrases = Vec::new();
        for (now, changed) in [
            (between, State::ExpandedState),
            (closed, State::Collapsed),
            (between, State::Collapsed),
            (open, State::ExpandedState),
        ] {
            phrases.extend(decide_change_state(tree, said, now, changed));
            said = remember_state(said, now, changed);
        }
        let expected = [State::Collapsed, State::ExpandedState].map(PresentationData::State);
        assert_eq!(phrases, expected);
    }

    // The branch opens without the end of its closed state, and it closes again in one batch.
    #[test]
    fn a_branch_that_closes_again_says_it() {
        let states = |more: &[State]| {
            let mut all = vec![State::Focused, State::Expandable];
            all.extend(more);
            item_set(&all)
        };
        let (open, between, closed) = (
            states(&[State::ExpandedState]),
            states(&[]),
            states(&[State::Collapsed]),
        );
        let (expanded, collapsed) = (State::ExpandedState, State::Collapsed);
        for last in [[expanded, collapsed], [collapsed, expanded]] {
            let mut said = open;
            let mut phrases = Vec::new();
            for (now, changes) in [
                (between, &[expanded][..]),
                (open, &[expanded]),
                (closed, &last),
            ] {
                let before = said;
                for &changed in changes {
                    phrases.extend(decide_change_state(
                        Role::ElementOfTree,
                        before,
                        now,
                        changed,
                    ));
                    said = remember_state(said, now, changed);
                }
            }
            let expected = [collapsed, expanded, collapsed].map(PresentationData::State);
            assert_eq!(phrases, expected);
        }
    }

    // Says the changes of some batches, each one with its final states.
    fn replay(role: Role, first: &[State], batches: &[(&[State], &[State])]) -> Vec<String> {
        let mut said = focused(first);
        let mut phrases = Vec::new();
        for (now, changes) in batches {
            let (before, now) = (said, focused(now));
            for &changed in *changes {
                phrases.extend(decide_change_state(role, before, now, changed));
                said = remember_state(said, now, changed);
            }
        }
        let name = |phrase: PresentationData| match phrase {
            PresentationData::State(state) => format!("{state:?}"),
            PresentationData::StateAbsent(state) => format!("no {state:?}"),
            _ => String::new(),
        };
        phrases.into_iter().map(name).collect()
    }

    // A branch that says both ends at once is not known, until one of them goes away.
    #[test]
    fn both_ends_at_once_are_said_when_one_stays() {
        let (open, closed, tree) = (State::ExpandedState, State::Collapsed, State::Expandable);
        for changes in [[open, closed], [closed, open]] {
            for (lost, stays) in [(open, closed), (closed, open)] {
                let batches = [
                    (&[tree, open, closed][..], &changes[..]),
                    (&[tree, stays], &[lost]),
                ];
                let said = replay(Role::ElementOfTree, &[tree], &batches);
                assert_eq!(said, [format!("{stays:?}")]);
            }
        }
    }

    // A branch that said both ends and loses them together is closed, and it says so once.
    #[test]
    fn both_ends_that_go_away_together_close_the_branch() {
        let (open, closed, tree) = (State::ExpandedState, State::Collapsed, State::Expandable);
        for changes in [[open, closed], [closed, open]] {
            let first = [tree, open, closed];
            let batches = [(&[tree][..], &changes[..]), (&[tree, closed], &[closed])];
            assert_eq!(replay(Role::ElementOfTree, &first, &batches), ["Collapsed"]);
            // what cannot be expanded any more is neither open nor closed
            let plain = replay(Role::ElementOfTree, &first, &[(&[], &changes[..])]);
            assert_eq!(plain, [""; 0]);
        }
    }

    // A partly checked box tells how it ends, also if only the partial mark goes away.
    #[test]
    fn a_partial_mark_that_ends_says_the_mark() {
        let (partial, mark) = (State::Indeterminate, State::Marked);
        let say = |first: &[State], now: &[State], changes: &[State]| {
            replay(Role::CheckboxOfVerification, first, &[(now, changes)])
        };
        assert_eq!(say(&[partial], &[], &[partial]), ["no Marked"]);
        for changes in [[partial, mark], [mark, partial]] {
            assert_eq!(say(&[partial], &[mark], &changes), ["Marked"]);
            assert_eq!(say(&[partial, mark], &[], &changes), ["no Marked"]);
        }
        assert_eq!(say(&[partial, mark], &[mark], &[partial]), ["Marked"]);
        // a mark that comes with the partial one is not said
        let both = [partial, mark];
        assert_eq!(say(&[], &both, &both), ["Indeterminate"]);
        let button = replay(Role::ControlButton, &[partial], &[(&[], &[partial])]);
        assert_eq!(button, [""; 0]);
    }

    #[test]
    fn removing_one_of_pair_announces_the_opposite() {
        assert_eq!(
            say(
                Role::ElementOfTree,
                &[State::Expandable, State::ExpandedState],
                &[State::Expandable],
                State::ExpandedState
            ),
            Some(PresentationData::State(State::Collapsed))
        );
    }

    #[test]
    fn collapsed_is_reported_only_when_expandable() {
        let tree = Role::ElementOfTree;
        assert_eq!(say(tree, &[], &[State::Collapsed], State::Collapsed), None);
        assert_eq!(
            say(tree, &[State::ExpandedState], &[], State::ExpandedState),
            None
        );
        assert_eq!(
            say(
                tree,
                &[],
                &[State::Expandable, State::Collapsed],
                State::Collapsed
            ),
            Some(PresentationData::State(State::Collapsed))
        );
    }

    // Announces the enabled edit only once, even if both changes coincide.
    #[test]
    fn read_only_overrides_editable_in_state_changes() {
        let text = Role::FieldOfText;
        let read_only = [State::OnlyReading];
        let editable = [State::Editable];
        let both = [State::OnlyReading, State::Editable];
        assert_eq!(say(text, &read_only, &both, State::Editable), None);
        assert_eq!(
            say(text, &both, &editable, State::OnlyReading),
            Some(PresentationData::State(State::Editable))
        );
        assert_eq!(say(text, &read_only, &editable, State::OnlyReading), None);
        assert_eq!(
            say(text, &read_only, &editable, State::Editable),
            Some(PresentationData::State(State::Editable))
        );
    }

    #[test]
    fn unselected_state_is_reported_only_when_selectable() {
        let row_entry = Role::ElementOfList;
        assert_eq!(say(row_entry, &[State::Picked], &[], State::Picked), None);
        assert_eq!(
            say(
                row_entry,
                &[State::Picked],
                &[State::Selectable],
                State::Picked
            ),
            Some(PresentationData::StateAbsent(State::Picked))
        );
        assert_eq!(
            say(row_entry, &[], &[State::Picked], State::Picked),
            Some(PresentationData::State(State::Picked))
        );
    }

    #[test]
    fn unpressed_is_announced_only_for_toggle_buttons() {
        assert_eq!(
            say(Role::ButtonOfToggle, &[State::Pressed], &[], State::Pressed),
            Some(PresentationData::StateAbsent(State::Pressed))
        );
        assert_eq!(
            say(Role::ControlButton, &[State::Pressed], &[], State::Pressed),
            None
        );
    }

    #[test]
    fn stale_object_does_not_announce_changes() {
        let checkbox = Role::CheckboxOfVerification;
        for mark in [State::Obsolete, State::Stale] {
            assert_eq!(
                say(checkbox, &[], &[State::Marked, mark], State::Marked),
                None
            );
            assert!(!object_current(item_set(&[mark])));
        }
        assert!(object_current(focused(&[State::Marked])));
    }

    #[test]
    fn object_that_lost_focus_does_not_announce_changes() {
        let without_focus = item_set(&[State::Marked, State::Sensitive]);
        assert_eq!(
            decide_change_state(
                Role::CheckboxOfVerification,
                StateSet::default(),
                without_focus,
                State::Marked
            ),
            None
        );
    }

    #[test]
    fn already_reported_state_is_not_repeated() {
        let flagged = [State::Marked];
        assert_eq!(
            say(
                Role::CheckboxOfVerification,
                &flagged,
                &flagged,
                State::Marked
            ),
            None
        );
        let recalled_state = remember_state(focused(&[]), focused(&flagged), State::Marked);
        assert!(recalled_state.includes(State::Marked));
        let forgotten = remember_state(recalled_state, focused(&[]), State::Marked);
        assert!(!forgotten.includes(State::Marked));
    }

    #[test]
    fn without_opposite_phrase_removed_state_is_silent_and_set_state_is_announced() {
        let entry = Role::FieldOfText;
        assert_eq!(say(entry, &[State::Editable], &[], State::Editable), None);
        assert_eq!(
            say(entry, &[], &[State::Editable], State::Editable),
            Some(PresentationData::State(State::Editable))
        );
        // Becoming insensitive has no phrase when it changes: when focused, it does say «no
        // disponible»
        assert_eq!(
            decide_change_state(
                Role::ControlButton,
                focused(&[]),
                item_set(&[State::Focused]),
                State::Sensitive
            ),
            None
        );
    }

    fn accessible_object(role: Role, states: StateSet) -> AccessibleObject<'static> {
        AccessibleObject {
            id: ObjectId::new(1).unwrap(),
            role,
            states,
            object_name: None,
            details: None,
            parent_node: None,
            amount_children: None,
            size_of_group: None,
            index_in_parent: None,
            attributes: Attributes::default(),
        }
    }

    #[test]
    fn collapsed_focus_requires_expandable_and_verifiable_state() {
        let says_collapsed = |states: &[State]| {
            sort_presentation(&[], accessible_object(Role::ElementOfTree, focused(states)))
                .any(|data_record| data_record == PresentationData::State(State::Collapsed))
        };
        assert!(!says_collapsed(&[State::Collapsed]));
        assert!(says_collapsed(&[State::Collapsed, State::Expandable]));
        let says_no_marked = |states: &[State]| {
            sort_presentation(&[], accessible_object(Role::ElementOfMenu, focused(states)))
                .any(|data_record| data_record == PresentationData::StateAbsent(State::Marked))
        };
        assert!(!says_no_marked(&[]));
        assert!(says_no_marked(&[State::Verifiable]));
    }
}
