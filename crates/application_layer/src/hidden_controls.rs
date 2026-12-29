//! The controls that an empty panel of a window has hidden, and which of them takes the focus back.
//!
//! Thunderbird and Firefox give the focus to a panel when a window opens, sometimes after the control that
//! really has it. Nobody can tell such a panel from any other new control until its answers come, and there
//! may be several of them.

use domain::{ObjectAddress, ObjectId, ReferenceObject};

/// Controls that are kept, which is more than the panels that a window has been seen to focus.
const CAPACITY: usize = 4;

/// The controls that lost their place to objects that nobody knew, from the first to the last.
#[derive(Debug)]
pub struct HiddenControls(Vec<ObjectAddress>);

impl Default for HiddenControls {
    // The memory is reserved once, at the start.
    fn default() -> Self {
        Self(Vec::with_capacity(CAPACITY))
    }
}

/// An object of the focus, and whether it is known what it is.
#[derive(Clone, Copy, Debug)]
pub struct FocusedObject<'a> {
    pub reference: ReferenceObject<'a>,
    pub is_known: bool,
}

impl HiddenControls {
    /// Leaves all of them.
    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// Tells whether there is none.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Keeps the control that loses its place, if nobody knows yet what the new object is.
    pub fn note(&mut self, control: FocusedObject<'_>, new: FocusedObject<'_>) {
        let may_be_panel = control.reference.sender == new.reference.sender && !new.is_known;
        // Only an object that is not known may be one more panel, before or after this one.
        if !may_be_panel || control.is_known {
            self.clear();
        }
        if !may_be_panel {
            return;
        }
        if self.0.len() == CAPACITY {
            // The first one is the control that was really there.
            self.0.remove(1);
        }
        self.0
            .extend(ObjectAddress::from_reference(control.reference));
    }

    /// Takes the last control that is not known to be a panel too.
    pub fn take_last(
        &mut self,
        is_panel: impl Fn(ReferenceObject<'_>) -> bool,
    ) -> Option<ObjectAddress> {
        while let Some(control) = self.0.pop() {
            if !is_panel(control.as_reference()) {
                return Some(control);
            }
        }
        None
    }
}

/// What is known of a hidden control when its panel is left.
#[derive(Clone, Copy, Debug)]
pub struct HiddenState {
    pub has_focus: bool,
    /// Its window, and the one of the panel.
    pub window: Option<ObjectId>,
    pub panel_window: Option<ObjectId>,
    pub is_announced: bool,
}

impl HiddenState {
    /// Tells whether the control still has the focus in the window of the panel, because a window that has
    /// just opened hides the control of the one before. One that was already said needs both windows known.
    #[must_use]
    pub fn takes_back(self) -> bool {
        let is_there = match (self.window, self.panel_window) {
            (Some(window), Some(panel_window)) => window == panel_window,
            _ => !self.is_announced,
        };
        self.has_focus && is_there
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    // Follow the focus through these objects of an application, and tell where it goes back.
    fn back_from(path: &[&str], known: &[&str], panels: &[&str]) -> Vec<String> {
        let object = |file_path| FocusedObject {
            reference: ReferenceObject {
                sender: ":1.7",
                file_path,
            },
            is_known: known.contains(&file_path),
        };
        let mut hidden = HiddenControls::default();
        for pair in path.windows(2) {
            hidden.note(object(pair[0]), object(pair[1]));
        }
        let mut back = Vec::new();
        while let Some(control) = hidden.take_last(|object| panels.contains(&object.file_path)) {
            back.push(control.as_reference().file_path.to_owned());
        }
        assert!(hidden.is_empty());
        back
    }

    // Only an object that nobody knows may be an empty panel.
    #[test]
    fn a_control_is_kept_until_the_new_one_is_known() {
        assert_eq!(back_from(&["/body", "/new"], &["/body"], &[]), ["/body"]);
        let known = ["/body", "/panel"];
        assert_eq!(back_from(&["/body", "/panel"], &known, &[]), [""; 0]);
    }

    // The panel of another application hides nothing of this one.
    #[test]
    fn another_application_leaves_the_controls() {
        let object = |sender, file_path| FocusedObject {
            reference: ReferenceObject { sender, file_path },
            is_known: false,
        };
        let mut hidden = HiddenControls::default();
        hidden.note(object(":1.7", "/body"), object(":1.7", "/one"));
        hidden.note(object(":1.7", "/one"), object(":1.8", "/two"));
        assert!(hidden.is_empty());
    }

    // Several panels in a row do not hide the control that was there before them.
    #[test]
    fn several_panels_give_back_the_first_control() {
        let path = ["/body", "/one", "/two"];
        assert_eq!(back_from(&path, &["/body"], &[]), ["/one", "/body"]);
        // however many they are
        let many = ["/body", "/1", "/2", "/3", "/4", "/5", "/6"];
        let back = back_from(&many, &["/body"], &[]);
        assert_eq!(back, ["/5", "/4", "/3", "/body"]);
        // the first panel is known to be one by now
        assert_eq!(back_from(&path, &["/body"], &["/one"]), ["/body"]);
    }

    // The new field of the window comes back, and the one of the window before does not.
    #[test]
    fn a_control_goes_back_only_in_the_window_in_front() {
        let id = ObjectId::new;
        for (window, panel_window, is_announced, expected) in [
            (id(1), id(1), true, true),
            (id(1), id(2), true, false),
            (id(1), id(2), false, false),
            (None, id(2), false, true),
            (None, id(2), true, false),
        ] {
            let state = HiddenState {
                has_focus: true,
                window,
                panel_window,
                is_announced,
            };
            assert_eq!(state.takes_back(), expected, "{state:?}");
            let without_focus = HiddenState {
                has_focus: false,
                ..state
            };
            assert!(!without_focus.takes_back());
        }
    }
}
