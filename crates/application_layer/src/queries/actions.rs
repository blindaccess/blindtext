//! What an object lets do.

use std::fmt::Write as _;
use std::hash::{DefaultHasher, Hash, Hasher};

use domain::TextFixed;

const MAXIMUM_ACTIONS: usize = 32;
const NAME_CAPACITY: usize = 128;

/// Keeps the original position even if some action has no name.
#[derive(Clone, Copy)]
pub struct AvailableAction {
    index: i32,
    name: TextFixed<NAME_CAPACITY>,
    /// The mark of the whole name, which may not fit.
    mark: u64,
}

impl AvailableAction {
    /// The name announced by the provider.
    #[must_use]
    pub fn name(&self) -> &str {
        self.name.as_str()
    }

    /// Whether the name is longer than what was kept of it.
    #[must_use]
    pub const fn is_cut(&self) -> bool {
        self.name.trimmed()
    }

    /// The name, or nothing when it is too long to be whole. Only a whole one says what it does.
    #[must_use]
    pub fn whole_name(&self) -> &str {
        if self.name.trimmed() { "" } else { self.name() }
    }
}

impl AvailableAction {
    /// The place that the object gives to it.
    #[must_use]
    pub const fn index(&self) -> i32 {
        self.index
    }

    // Keep the name. Some applications write an empty key binding in its place.
    fn call(&mut self, name: &str) {
        let name = name.trim();
        let mut hasher = DefaultHasher::new();
        name.hash(&mut hasher);
        self.mark = hasher.finish();
        self.name.clear();
        if name != ";;" {
            let _ = self.name.write_str(name);
        }
    }
}

impl PartialEq for AvailableAction {
    /// The same action keeps its place and its name.
    fn eq(&self, other: &Self) -> bool {
        (self.index, self.mark, self.name()) == (other.index, other.mark, other.name())
    }
}

/// Bounded list of actions that the object identifies by name.
pub struct ObjectActions {
    items: [AvailableAction; MAXIMUM_ACTIONS],
    length: usize,
    /// Some action or some name did not come.
    incomplete: bool,
    /// Some action has no name in any language, so it cannot be told nor chosen.
    unnamed: bool,
}

impl Default for ObjectActions {
    fn default() -> Self {
        Self::new()
    }
}

impl ObjectActions {
    /// Reserves space to reuse across successive queries.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            items: [AvailableAction {
                index: 0,
                name: TextFixed::new(),
                mark: 0,
            }; MAXIMUM_ACTIONS],
            length: 0,
            incomplete: false,
            unnamed: false,
        }
    }

    /// Whether every action of the object is here, so that one of them can be chosen by itself.
    #[must_use]
    pub const fn is_whole(&self) -> bool {
        !self.incomplete
    }

    /// Whether every action of the object can be told.
    #[must_use]
    pub const fn tells_all(&self) -> bool {
        !self.incomplete && !self.unnamed
    }

    /// Returns the actions in the order the object published them.
    #[must_use]
    pub fn entries(&self) -> &[AvailableAction] {
        &self.items[..self.length]
    }

    /// Discards the previous list.
    pub const fn clear(&mut self) {
        self.length = 0;
        (self.incomplete, self.unnamed) = (false, false);
    }

    /// Adds the action of a place, or notes that there is no room for it.
    pub fn add(&mut self, index: i32, name: &str) -> bool {
        let Some(slot) = self.items.get_mut(self.length) else {
            self.incomplete = true;
            return false;
        };
        slot.index = index;
        slot.call(name);
        self.length += 1;
        true
    }

    /// The first action without a name, from this one on.
    #[must_use]
    pub fn next_unnamed(&self, start: usize) -> Option<usize> {
        let rest = self.entries().iter().enumerate().skip(start);
        rest.filter(|(_, action)| action.name.is_empty())
            .map(|(entry, _)| entry)
            .next()
    }

    /// Names an action that had come without a name, or notes that its name did not come.
    pub fn name(&mut self, entry: usize, name: Option<&str>) {
        match name {
            Some(name) => self.items[..self.length][entry].call(name),
            None => self.incomplete = true,
        }
    }

    /// Leaves out the actions that still lack a name.
    pub fn retain_named(&mut self) {
        let mut length = 0;
        for index in 0..self.length {
            let action = self.items[index];
            if !action.name.is_empty() {
                self.items[length] = action;
                length += 1;
            }
        }
        // one that nobody can name is still there
        self.unnamed |= length < self.length;
        self.length = length;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(names: &[&str]) -> ObjectActions {
        let mut actions = ObjectActions::new();
        for (index, name) in (0..).zip(names) {
            if !actions.add(index, name) {
                break;
            }
        }
        actions
    }

    // What does not fit may be another "click", or may change what a name says.
    #[test]
    fn an_incomplete_list_says_so() {
        let mut names = vec!["Close"; MAXIMUM_ACTIONS];
        assert!(list(&names).is_whole());
        names.push("click");
        let choices = list(&names);
        assert!(!choices.is_whole());
        assert_eq!(choices.entries().len(), MAXIMUM_ACTIONS);
        let long = format!("click{}secondary", " ".repeat(NAME_CAPACITY - 5));
        let choices = list(&[&long, "Close"]);
        assert_eq!(choices.entries()[0].whole_name(), "");
        assert_eq!(choices.entries()[1].whole_name(), "Close");
    }

    // Two actions may only differ in what does not fit, and one is not carried out for the other.
    #[test]
    fn a_long_name_is_not_taken_for_another_one() {
        let long = "ñ".repeat(NAME_CAPACITY);
        let (keep, delete) = (format!("{long} keep"), format!("{long} delete"));
        let action = |name: &str| list(&[name]).entries()[0];
        assert_eq!(action(&keep).name(), action(&delete).name());
        assert!(action(&keep) != action(&delete));
        assert!(action(&keep) == action(&keep) && action("Close") == action("Close"));
    }
}
