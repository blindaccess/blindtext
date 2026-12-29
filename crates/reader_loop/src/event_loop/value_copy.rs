use crate::applications::RequestSelectionText;
use application_layer::{
    marks::Key,
    queries::{AskedSelection, SelectionDifference},
    session_bus::{CLIPBOARD_TEXT, ClipboardAnswer, ClipboardQuestion},
};
use domain::{ObjectId, RangeText, TextFixed};

use super::{Coexistence, ReaderLoop};

/// What stands for an object without text in what was read.
const OBJECT: char = '\u{fffc}';
// The bullets of a page, which may be missing on one side.
const BULLETS: [&str; 4] = ["•", "◦", "▪", "‣"];
// What Firefox writes in the clipboard, after some spaces, instead of a bullet.
const MARK_OF_FIREFOX: &str = "*";

#[derive(Clone, Copy)]
pub(super) enum Phase {
    WaitState,
    ValueRange,
    /// The range is known, and its text has to be asked.
    Text(RangeText),
    Disambiguation,
    Clipboard,
}

#[derive(Clone, Copy)]
pub(super) struct CopyPending {
    pub(super) navigation_target: ObjectId,
    pub(super) key_button: Key,
    pub(super) phase: Phase,
}

pub(super) struct Duplicate {
    pub(super) pending: Option<CopyPending>,
    pub(super) last_change: Option<u64>,
    pub(super) selection: RequestSelectionText,
    pub(super) selected: TextFixed<CLIPBOARD_TEXT>,
    /// What the clipboard has, once it answers.
    pub(super) copied: TextFixed<CLIPBOARD_TEXT>,
}

pub(super) fn new() -> Duplicate {
    Duplicate {
        pending: None,
        last_change: None,
        selection: RequestSelectionText::default(),
        selected: TextFixed::new(),
        copied: TextFixed::new(),
    }
}

impl Duplicate {
    pub(super) fn advance_to(&mut self, phase: Phase) {
        if let Some(pending) = &mut self.pending {
            pending.phase = phase;
        }
    }
}

impl Duplicate {
    pub(super) fn text_confirmed(&self) -> Option<&str> {
        let spoken_text = self.copied.as_str();
        let selected = self.selected.as_str();
        // Each browser separates the paragraphs and marks the items of a list in its own way.
        let is_same = if self.selection.difference().is_some() {
            // The objects that could not be read are not in the clipboard.
            same_words(spoken_text, &selected.replace(OBJECT, ""))
        } else {
            spoken_text == selected
        };
        is_same.then_some(spoken_text)
    }

    // Whether all the selected text could be read.
    pub(super) fn is_whole(&self) -> bool {
        !self.selected.trimmed()
            && !self.selection.is_short()
            && self.selection.difference() != Some(SelectionDifference::TooLong)
    }
}

impl ReaderLoop {
    pub(super) fn cancel_clipboard_copied(&mut self) {
        let connection = self.coexistence.as_mut();
        if let Some(clipboard) = connection.and_then(Coexistence::clipboard) {
            clipboard.forget(ClipboardQuestion::LastCopy);
        }
    }

    pub(super) fn request_clipboard_copied(&mut self) {
        let connection = self.coexistence.as_mut();
        let is_asked = connection
            .and_then(Coexistence::clipboard)
            .is_some_and(|clipboard| clipboard.ask(ClipboardQuestion::LastCopy));
        if is_asked {
            self.value_copy.advance_to(Phase::Clipboard);
        } else {
            self.cancel_copy();
        }
    }

    pub(super) fn collect_clipboard_copied(&mut self) -> ClipboardAnswer {
        let connection = self.coexistence.as_mut();
        connection
            .and_then(Coexistence::clipboard)
            .map_or(ClipboardAnswer::Unavailable, |clipboard| {
                clipboard.answer(ClipboardQuestion::LastCopy, &mut self.value_copy.copied)
            })
    }
}

// The words of a text, and whether each one is only the mark of an item of a list. A star is one
// only in the clipboard: what the application shows has the star that somebody wrote.
fn words(text: &str, is_clipboard: bool) -> impl Iterator<Item = (&str, bool)> {
    text.lines().flat_map(move |line| {
        let indented = is_clipboard && line.starts_with(char::is_whitespace);
        line.split_whitespace()
            .enumerate()
            .map(move |(index, word)| {
                let mark = BULLETS.contains(&word) || (indented && word == MARK_OF_FIREFOX);
                (word, index == 0 && mark)
            })
    })
}

// Compare two texts by their words, without the marks that only one of them has.
fn same_words(clipboard: &str, selected: &str) -> bool {
    let mut one = words(clipboard, true).peekable();
    let mut other = words(selected, false).peekable();
    loop {
        match (one.peek().copied(), other.peek().copied()) {
            (None, None) => return true,
            (Some((word, _)), Some((same, _))) if word == same => {
                one.next();
                other.next();
            }
            (Some((_, true)), _) => {
                one.next();
            }
            (_, Some((_, true))) => {
                other.next();
            }
            _ => return false,
        }
    }
}

impl CopyPending {
    pub(super) fn new(navigation_target: ObjectId, key_button: Key) -> Self {
        Self {
            navigation_target,
            key_button,
            phase: Phase::WaitState,
        }
    }
}

#[cfg(test)]
mod test_suite {
    use super::same_words;

    // The paragraphs and the marks of a list may be written in another way, but not the text.
    #[test]
    fn compares_what_was_copied_by_its_words() {
        assert!(same_words("uno\n\ndos", "uno\ndos"));
        assert!(same_words("  * pan\n  * leche", "• pan\n• leche"));
        assert!(same_words("pan\nleche", "• pan\n• leche"));
        assert!(same_words("* pan", "* pan"));
        assert!(!same_words("x + y", "x - y"));
        assert!(!same_words("uno", "uno dos"));
        assert!(!same_words("-5", "5"));
        // a minus or a star of the text itself is never left out
        assert!(!same_words("total\n5", "total\n- 5"));
        assert!(!same_words("total\n5", "total\n* 5"));
        assert!(!same_words("total\n5", "total\n  * 5"));
        assert!(same_words("total\n  * 5", "total\n  * 5"));
    }
}
