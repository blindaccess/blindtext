//! Takes the keyboards that wait, one by one, while the terminal is still the user's.

use ffi_linux::WaitEpoll;

use super::attempt::{Attempt, FirstKeys, OwnInput, capture, witness_of};
use super::held::{HeldKeys, KeyChange};
use super::{Captured, ErrorKeyboardSet, KeyboardSet};

impl KeyboardSet {
    /// Captures the keyboards that wait and are idle.
    pub(super) fn capture_waiting<E: From<ErrorKeyboardSet>>(
        &mut self,
        epoll: &WaitEpoll,
        decide: &mut impl FnMut(KeyChange) -> Result<bool, E>,
    ) -> Result<(), E> {
        let indexes = std::mem::take(&mut self.waiting);
        let is_ours = |keyboards: &Self| keyboards.terminal.is_ours();
        let left = try_while(self, indexes, is_ours, |keyboards, index| {
            keyboards.capture_one(index, epoll, decide)
        })?;
        self.waiting.extend(left);
        Ok(())
    }

    /// Tries one keyboard, which goes on waiting if it could not be kept.
    fn capture_one<E: From<ErrorKeyboardSet>>(
        &mut self,
        index: u32,
        epoll: &WaitEpoll,
        decide: &mut impl FnMut(KeyChange) -> Result<bool, E>,
    ) -> Result<(), E> {
        match capture(index, self.output.sysname()) {
            // another person may be typing since the capture, so the reader must not know these keys
            Attempt::Captured(input, first) if !self.terminal.is_ours() => {
                Ok(self.let_go(index, input, first)?)
            }
            Attempt::Captured(input, first) => {
                epoll
                    .add_to_end(&input, u64::from(index), false)
                    .map_err(ErrorKeyboardSet::from)?;
                self.captured.push(Captured {
                    index,
                    input,
                    held: HeldKeys::new(),
                    owed: Vec::new(),
                    is_unsure: false,
                });
                self.deliver_first(first, decide)
            }
            Attempt::GivenBack(first) => {
                self.waiting.push(index);
                Ok(self.pay_back(&first)?)
            }
            Attempt::InUse => {
                self.waiting.push(index);
                Ok(())
            }
            Attempt::Unsuitable => Ok(()),
        }
    }

    /// Frees a keyboard that was just taken, and gives the visible session what came meanwhile.
    fn let_go(
        &mut self,
        index: u32,
        input: OwnInput,
        mut first: FirstKeys,
    ) -> Result<(), ErrorKeyboardSet> {
        self.waiting.push(index);
        input.close(witness_of(index), &mut first.events);
        self.pay_back(&first)
    }
}

/// Tries each keyboard while the terminal is the user's, and gives the ones that nobody tried. The
/// first keys of one may tell that the terminal has changed.
fn try_while<S, E>(
    keyboards: &mut S,
    indexes: Vec<u32>,
    is_ours: impl Fn(&S) -> bool,
    mut attempt: impl FnMut(&mut S, u32) -> Result<(), E>,
) -> Result<Vec<u32>, E> {
    let mut left = Vec::new();
    for index in indexes {
        if left.is_empty() && is_ours(keyboards) {
            attempt(keyboards, index)?;
        } else {
            left.push(index);
        }
    }
    Ok(left)
}

#[cfg(test)]
mod test_suite {
    use super::try_while;

    // The first keys of one keyboard show that the terminal changed, so the next one is not taken.
    #[test]
    fn a_change_of_terminal_leaves_the_next_keyboards_waiting() {
        let mut state = (true, Vec::new());
        let attempt = |state: &mut (bool, Vec<u32>), index| {
            state.1.push(index);
            state.0 = index != 4;
            Ok::<(), ()>(())
        };
        let left = try_while(&mut state, vec![3, 4, 5, 6], |state| state.0, attempt);
        assert_eq!((left, state.1), (Ok(vec![5, 6]), vec![3, 4]));
        let mut away = (false, Vec::new());
        let left = try_while(&mut away, vec![3], |state| state.0, attempt);
        assert_eq!((left, away.1), (Ok(vec![3]), vec![]));
    }
}
