//! The states that were said of the focus, to say only the ones that change.

use domain::{
    ObjectId, PresentationData, Role, State, StateSet, decide_change_state, remember_state,
};

/// The states that the last announcement of the focus had, and the object that has them.
#[derive(Clone, Copy, Debug)]
pub struct SpokenStates {
    object: ObjectId,
    states: StateSet,
}

impl SpokenStates {
    /// Everything that the object has now was said.
    #[must_use]
    pub const fn new(object: ObjectId, states: StateSet) -> Self {
        Self { object, states }
    }

    /// Tells whether these are the states of an object.
    #[must_use]
    pub fn is_of(&self, object: ObjectId) -> bool {
        self.object == object
    }

    /// Tells whether the value of the entry has just become wrong.
    #[must_use]
    pub fn becomes_invalid(&self, changed: &[Option<State>], now: StateSet) -> bool {
        changed.contains(&Some(State::InputInvalidates))
            && !self.states.includes(State::InputInvalidates)
            && now.includes(State::InputInvalidates)
    }

    /// Takes the changes of a batch, and gives what is said of each one, in order.
    pub fn follow(
        &mut self,
        changed: &[Option<State>],
        (role, now): (Role, StateSet),
        mut say: impl FnMut(PresentationData),
    ) {
        let before = self.states;
        for &state in changed.iter().flatten() {
            self.states = remember_state(self.states, now, state);
            if let Some(data) = decide_change_state(role, before, now, state) {
                say(data);
            }
        }
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    fn set(states: &[State]) -> StateSet {
        let mut all = StateSet::default();
        for state in states {
            all.insert_item(*state);
        }
        all
    }

    // A box that is checked is told once, and the same notice again changes nothing.
    #[test]
    fn a_change_is_said_once() {
        let object = ObjectId::new(1).unwrap();
        let mut spoken = SpokenStates::new(object, set(&[State::Focused]));
        let checked = set(&[State::Focused, State::Marked]);
        let mut changes = |states: &[Option<State>]| {
            let mut said = 0;
            let role = Role::CheckboxOfVerification;
            spoken.follow(states, (role, checked), |_| said += 1);
            said
        };
        assert_eq!(changes(&[Some(State::Marked), None]), 1);
        assert_eq!(changes(&[Some(State::Marked)]), 0);
    }

    // GTK4 selects a row after it takes the focus. Whether the change comes before or after the second
    // part of the focus is read, the user hears it once.
    #[test]
    fn the_selection_of_a_row_is_said_once() {
        let object = ObjectId::new(1).unwrap();
        let focused = set(&[State::Focused, State::Selectable]);
        let selected = set(&[State::Focused, State::Selectable, State::Picked]);
        for (told_with_focus, expected) in [(focused, 1), (selected, 0)] {
            let mut spoken = SpokenStates::new(object, told_with_focus);
            let mut said = Vec::new();
            for _ in 0..2 {
                let changed = [Some(State::Picked)];
                spoken.follow(&changed, (Role::ElementOfList, selected), |data| {
                    said.push(data == PresentationData::State(State::Picked));
                });
            }
            assert_eq!(said, vec![true; expected]);
        }
    }

    // Only a value that was right before becomes wrong.
    #[test]
    fn a_wrong_value_is_new_only_once() {
        let object = ObjectId::new(1).unwrap();
        let wrong = set(&[State::InputInvalidates]);
        let changed = [Some(State::InputInvalidates)];
        let before = SpokenStates::new(object, StateSet::default());
        assert!(before.is_of(object) && before.becomes_invalid(&changed, wrong));
        assert!(!before.becomes_invalid(&changed, StateSet::default()));
        assert!(!before.becomes_invalid(&[None], wrong));
        assert!(!SpokenStates::new(object, wrong).becomes_invalid(&changed, wrong));
    }
}
