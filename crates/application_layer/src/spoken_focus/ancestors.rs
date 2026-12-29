//! What is around the focus, and what of it the user knows.

use domain::{MAXIMUM_ANCESTORS, ObjectId, ancestors_new};

/// It fills the places after the end of a chain, which are never read.
const NOBODY: ObjectId = match ObjectId::new(1) {
    Some(id) => id,
    None => panic!("one is not zero"),
};

/// The ancestors of an object, from the window inwards, without reserving memory.
#[derive(Clone, Copy, Debug)]
pub struct AncestorChain {
    ids: [ObjectId; MAXIMUM_ANCESTORS],
    length: usize,
}

impl Default for AncestorChain {
    fn default() -> Self {
        Self {
            ids: [NOBODY; MAXIMUM_ANCESTORS],
            length: 0,
        }
    }
}

impl AncestorChain {
    /// Takes the chain that is written in the buffer, whose length comes back.
    pub fn read(write: impl FnOnce(&mut [ObjectId; MAXIMUM_ANCESTORS]) -> usize) -> Self {
        let mut chain = Self::default();
        chain.length = write(&mut chain.ids).min(MAXIMUM_ANCESTORS);
        chain
    }

    /// The ancestors, from the window inwards.
    #[must_use]
    pub fn as_slice(&self) -> &[ObjectId] {
        self.ids.get(..self.length).unwrap_or_default()
    }

    /// Leaves only the first ones.
    #[must_use]
    pub fn up_to(mut self, length: usize) -> Self {
        self.length = self.length.min(length);
        self
    }
}

/// The chain of the focus, and the one that the user knows.
#[derive(Clone, Copy, Debug, Default)]
pub struct FocusAncestors {
    known: AncestorChain,
    around: AncestorChain,
}

impl FocusAncestors {
    /// What the user knows by now.
    #[must_use]
    pub const fn known(&self) -> &AncestorChain {
        &self.known
    }

    /// Takes what the user knows from now on.
    pub const fn know(&mut self, chain: AncestorChain) {
        self.known = chain;
    }

    /// Tells whether an object is around the focus.
    #[must_use]
    pub fn are_around(&self, object: ObjectId) -> bool {
        self.around.as_slice().contains(&object)
    }

    /// The part of the chain of a new focus that the user has not heard.
    #[must_use]
    pub fn new_in<'a>(&self, chain: &'a AncestorChain) -> &'a [ObjectId] {
        ancestors_new(self.known.as_slice(), chain.as_slice())
    }

    /// Goes to a focus. A window, such as a frame of the desktop, does not take the place of what is known
    /// around the last control.
    pub const fn enter(&mut self, chain: AncestorChain, is_window: bool) {
        self.around = chain;
        if !is_window {
            self.known = chain;
        }
    }

    /// The window was said by its title, before anybody knew where it is. Then what goes up to it is known,
    /// and what comes right after it only if it was before.
    pub fn know_title(&mut self, chain: &AncestorChain, window: ObjectId) -> bool {
        let ids = chain.as_slice();
        let Some(place) = ids.iter().position(|ancestor| *ancestor == window) else {
            return false;
        };
        let known = self.known.as_slice();
        let inside = ids.iter().skip(place + 1);
        let also = inside
            .take_while(|ancestor| known.contains(ancestor))
            .count();
        self.known = chain.up_to(place + 1 + also);
        true
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    fn id(number: u32) -> ObjectId {
        ObjectId::new(number).unwrap()
    }

    fn chain(ids: &[u32]) -> AncestorChain {
        AncestorChain::read(|buffer| {
            for (slot, number) in buffer.iter_mut().zip(ids) {
                *slot = id(*number);
            }
            ids.len()
        })
    }

    fn new_in(ancestors: &FocusAncestors, ids: &[u32]) -> Vec<u32> {
        let chain = chain(ids);
        let new = ancestors.new_in(&chain);
        new.iter().map(|ancestor| ancestor.input_value()).collect()
    }

    // Another control of the same dialog does not say the window again.
    #[test]
    fn only_what_is_new_around_the_focus_is_said() {
        let mut ancestors = FocusAncestors::default();
        assert_eq!(new_in(&ancestors, &[1, 2]), [1, 2]);
        ancestors.enter(chain(&[1, 2]), false);
        assert_eq!(new_in(&ancestors, &[1, 2, 3]), [3]);
        assert!(ancestors.are_around(id(2)) && !ancestors.are_around(id(3)));
        // a frame of the desktop has nothing around, and the dialog is still known after it
        ancestors.enter(chain(&[]), true);
        assert!(!ancestors.are_around(id(2)));
        assert_eq!(new_in(&ancestors, &[1, 2]), [0_u32; 0]);
    }

    // The title of a window was said, and then its focus tells where that window is.
    #[test]
    fn a_window_that_was_said_by_its_title_is_known() {
        let mut ancestors = FocusAncestors::default();
        assert!(!ancestors.know_title(&chain(&[1, 2]), id(9)));
        assert!(ancestors.know_title(&chain(&[1, 2, 3]), id(2)));
        assert_eq!(new_in(&ancestors, &[1, 2, 3]), [3]);
        // what was known inside that window goes on being known
        ancestors.know(chain(&[2, 3]));
        assert!(ancestors.know_title(&chain(&[1, 2, 3, 4]), id(2)));
        assert_eq!(new_in(&ancestors, &[1, 2, 3, 4]), [4]);
    }

    // Only the ancestors that the reader follows are kept.
    #[test]
    fn a_long_chain_is_kept_up_to_its_limit() {
        let ids: Vec<_> = (1..=20).collect();
        let long = chain(&ids);
        assert_eq!(long.as_slice().len(), MAXIMUM_ANCESTORS);
        assert_eq!(long.up_to(2).as_slice(), [id(1), id(2)]);
        assert_eq!(long.up_to(99).as_slice().len(), MAXIMUM_ANCESTORS);
    }
}
