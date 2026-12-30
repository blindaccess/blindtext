//! The order in which a selection is read through the objects of an editor.
//!
//! The text of an object has a mark in the place of each object inside it, and each of them knows
//! which part of its own text is selected. Nothing here talks to the application.

use application_layer::queries::{IndexLink, SelectionDifference};
use std::cmp::Ordering;
use std::fmt::Write as _;
use std::hash::{DefaultHasher, Hash, Hasher};

use accessible_mirror::Question;
use domain::{RangeText, SelectedParts, TextFixed};

use super::super::{CAPACITY_REFERENCE, OBJECT_REPLACEMENT};
use super::measure;

/// What stands for an object whose text cannot be read.
const UNREADABLE: &str = "\u{fffc}";
const MAXIMUM_LEVELS: usize = 8;
/// Characters of one object that are asked at once.
const PIECE: usize = 1024;

/// The selected part of an object that stands in the place of a mark.
pub(super) struct Selected<'a> {
    pub(super) path: &'a str,
    pub(super) range: RangeText,
    /// Whether it is a line of its own.
    pub(super) is_block: bool,
    /// The question that gave its role, which is not to change while it is read.
    pub(super) role: Option<Question>,
}

/// An object whose selected text is being read.
struct Level {
    path: TextFixed<CAPACITY_REFERENCE>,
    start: usize,
    /// What is left of its selected text.
    next: usize,
    end: usize,
    /// Marks that come one after the other from there.
    marks: usize,
    /// The next object, among those that its text has.
    link: Option<IndexLink>,
    /// Whether the text that follows it goes in another line.
    is_block: bool,
    role: Option<Question>,
}

/// What the walk has to ask to go on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Need {
    Text(RangeText),
    /// The object of the mark in this place.
    Object(usize),
    Nothing,
}

/// Follows the objects of a selection and compares it with the one before.
pub(super) struct Walk {
    levels: Vec<Level>,
    /// The objects that gave their text and were left, with the question that gave their role.
    left: Vec<(Question, TextFixed<CAPACITY_REFERENCE>)>,
    found: SelectedParts,
    known: SelectedParts,
    /// Characters that were not selected before, and characters that already were.
    added: usize,
    kept: usize,
    has_objects: bool,
    /// An object gave less text than what it says to have selected.
    pub(super) is_partial: bool,
    /// Whether the known selection goes into objects.
    pub(super) is_inside: bool,
    /// The range of the focus to compare with, if the known selection has no objects.
    pub(super) plain: Option<RangeText>,
}

impl Walk {
    pub(super) fn new() -> Self {
        Self {
            levels: Vec::with_capacity(MAXIMUM_LEVELS),
            left: Vec::new(),
            found: SelectedParts::new(),
            known: SelectedParts::new(),
            added: 0,
            kept: 0,
            has_objects: false,
            is_partial: false,
            is_inside: false,
            plain: None,
        }
    }

    // Start with the selected part of the focus.
    pub(super) fn begin(&mut self, path: &str, range: RangeText) {
        self.levels.clear();
        self.left.clear();
        self.found.clear();
        (self.added, self.kept) = (0, 0);
        (self.has_objects, self.is_partial) = (false, false);
        if !self.is_inside {
            self.known.clear();
            if let Some(plain) = self.plain {
                // nobody has read it, so its places are all that is known of its characters
                self.known
                    .add(identity(path), plain, plain.sequence_length());
            }
        }
        self.push(&Selected {
            path,
            range,
            is_block: false,
            role: None,
        });
    }

    fn push(&mut self, object: &Selected<'_>) {
        let mut level = Level {
            path: TextFixed::new(),
            start: object.range.start(),
            next: object.range.start(),
            end: object.range.end(),
            marks: 0,
            link: None,
            is_block: object.is_block,
            role: object.role,
        };
        let _ = level.path.write_str(object.path);
        self.levels.push(level);
    }

    // The objects inside the focus that are being read, with the question that gave their role.
    pub(super) fn roles(&self) -> impl Iterator<Item = (Question, &str)> {
        self.levels
            .iter()
            .filter_map(|level| Some((level.role?, level.path.as_str())))
    }

    // The objects that were left, whose text is already written.
    pub(super) fn left(&self) -> impl Iterator<Item = (Question, &str)> {
        self.left.iter().map(|(role, path)| (*role, path.as_str()))
    }

    // Leave the object that is being read, but remember whose text it was.
    fn leave(&mut self) {
        if let Some(level) = self.levels.pop()
            && let Some(role) = level.role
        {
            self.left.push((role, level.path));
        }
    }

    fn leave_all(&mut self) {
        while !self.levels.is_empty() {
            self.leave();
        }
    }

    // The object that is being read.
    pub(super) fn path(&self) -> &str {
        self.levels.last().map_or("", |level| level.path.as_str())
    }

    // The number of the next object in it, if one before it was already found.
    pub(super) fn link(&self) -> Option<IndexLink> {
        self.levels.last().and_then(|level| level.link)
    }

    // Leave the objects that have no more text, and tell what to ask.
    pub(super) fn need<const N: usize>(&mut self, out: &mut TextFixed<N>) -> Need {
        if !self.found.is_complete() {
            // There are too many objects to follow, so the rest would change nothing.
            self.leave_all();
        }
        while let Some(level) = self.levels.last() {
            if level.next < level.end {
                if level.marks > 0 {
                    return Need::Object(level.next);
                }
                let end = level.end.min(level.next + PIECE);
                return RangeText::new(level.next, end, end).map_or(Need::Nothing, Need::Text);
            }
            let is_block = level.is_block;
            self.leave();
            self.pass_mark(is_block, out);
        }
        Need::Nothing
    }

    // Take the piece that was asked. One that is longer is left, because nobody knows which part of it is the
    // selected one.
    pub(super) fn take_asked<const N: usize>(
        &mut self,
        text: &str,
        out: &mut TextFixed<N>,
    ) -> bool {
        let fits = self.levels.last().is_none_or(|level| {
            let asked = level.end.min(level.next + PIECE) - level.next;
            measure(text, asked) != Ordering::Greater
        });
        if fits {
            self.take_text(text, out);
        }
        fits
    }

    // Take the text up to its first mark, and count the marks that come one after the other.
    fn take_text<const N: usize>(&mut self, text: &str, out: &mut TextFixed<N>) {
        let is_inner = self.levels.len() > 1;
        let Some(level) = self.levels.last_mut() else {
            return;
        };
        if text.is_empty() && is_inner && level.next == level.start {
            // The object gave nothing of the text that it says to have, so its mark stays.
            self.leave();
            self.pass_unreadable(out);
            return;
        }
        let (object, start) = (identity(level.path.as_str()), level.next);
        let is_wide = counts_in_utf16(text, level.end.min(start + PIECE) - start);
        let text = if is_wide {
            text
        } else {
            first_characters(text, level.end - start)
        };
        let (before, rest) = text.split_at(text.find(OBJECT_REPLACEMENT).unwrap_or(text.len()));
        let is_mark = |character: &char| *character == OBJECT_REPLACEMENT;
        level.marks = rest.chars().take_while(is_mark).count();
        level.next = start + before.chars().map(|it| width(it, is_wide)).sum::<usize>();
        if text.is_empty() {
            // The object has less text than what it said. Only its last line break may not count.
            self.is_partial |= level.end - level.next > 1;
            level.next = level.end;
        }
        self.compare(object, start, (before, is_wide), out);
    }

    // Read the selected part of the object of the mark, or go on if it has none.
    pub(super) fn enter<const N: usize>(&mut self, object: &Selected<'_>, out: &mut TextFixed<N>) {
        self.has_objects = true;
        if object.range.is_empty_value() {
            self.pass_mark(object.is_block, out);
        } else if self.levels.len() < MAXIMUM_LEVELS {
            self.push(object);
        } else {
            self.pass_unreadable(out);
        }
    }

    // Keep the number of the object of the mark, which tells that of the next one.
    pub(super) fn note_link(&mut self, link: Option<IndexLink>) {
        if let Some(level) = self.levels.last_mut() {
            level.link = link;
        }
    }

    // Go on after an object. If more text follows it, that text is in another line.
    fn pass_mark<const N: usize>(&mut self, is_block: bool, out: &mut TextFixed<N>) {
        if let Some((object, place, is_last)) = self.pass()
            && is_block
            && !is_last
        {
            self.compare(object, place, ("\n", false), out);
        }
    }

    // An object whose text cannot be read counts as one character, and its mark stays.
    pub(super) fn pass_unreadable<const N: usize>(&mut self, out: &mut TextFixed<N>) {
        self.has_objects = true;
        if let Some((object, place, _)) = self.pass() {
            self.compare(object, place, (UNREADABLE, false), out);
        }
    }

    // Leave the mark behind. Give its object, its place and whether the selection ends there.
    fn pass(&mut self) -> Option<(u64, usize, bool)> {
        let level = self.levels.last_mut()?;
        let place = level.next;
        level.next += 1;
        level.marks = level.marks.saturating_sub(1);
        level.link = level.link.and_then(IndexLink::following);
        Some((
            identity(level.path.as_str()),
            place,
            level.next >= level.end,
        ))
    }

    // Write the characters that were not selected before. Their places are the ones of the
    // application, which may count some of them as two.
    fn compare<const N: usize>(
        &mut self,
        object: u64,
        start: usize,
        (text, is_wide): (&str, bool),
        out: &mut TextFixed<N>,
    ) {
        let mut end = start;
        for character in text.chars() {
            if self.count(object, end) && !out.trimmed() {
                let _ = out.write_char(character);
            }
            // of a range that nobody read only the places are known, and this one takes two of them
            if !self.is_inside && self.known.has(object, end) {
                self.kept += width(character, is_wide) - 1;
            }
            end += width(character, is_wide);
        }
        self.note(object, start, end, text.chars().count());
    }

    // Count one character, and tell whether it is new.
    fn count(&mut self, object: u64, place: usize) -> bool {
        let is_known = self.known.has(object, place);
        if is_known {
            self.kept += 1;
        } else {
            self.added += 1;
        }
        !is_known
    }

    fn note(&mut self, object: u64, start: usize, end: usize, characters: usize) {
        if let Ok(range) = RangeText::new(start, end, end) {
            self.found.add(object, range, characters);
        }
    }

    // Stop before the end, and say so.
    pub(super) fn give_up(&mut self) {
        self.leave_all();
        self.has_objects = true;
        self.found.give_up();
    }

    pub(super) fn difference(&self) -> SelectionDifference {
        if self.found.is_complete() {
            SelectionDifference::Characters {
                added: self.added,
                withdrawn: self.known.total().saturating_sub(self.kept),
            }
        } else {
            SelectionDifference::TooLong
        }
    }

    // Characters that were selected, unless there were too many to follow.
    pub(super) fn known_total(&self) -> Option<usize> {
        (self.is_inside && self.known.is_complete()).then(|| self.known.total())
    }

    // Compare the next selection with this one. Of one that is too long nothing is known.
    pub(super) fn remember(&mut self) {
        std::mem::swap(&mut self.known, &mut self.found);
        self.is_inside = self.has_objects;
        // of a selection that was read only in part nobody knows how many characters it has
        if self.is_partial || !self.known.is_complete() {
            self.known.clear();
            self.known.give_up();
        }
    }

    pub(super) fn forget(&mut self) {
        self.known.clear();
        self.is_inside = false;
        self.plain = None;
    }
}

// Tell whether an application counts the characters outside the basic plane as two: only so is the
// text as long as what was asked.
pub(in crate::service::batch) fn counts_in_utf16(text: &str, asked: usize) -> bool {
    text.chars().count() != asked && text.encode_utf16().count() == asked
}

// The places that a character takes in the text of an application.
pub(in crate::service::batch) const fn width(character: char, is_wide: bool) -> usize {
    if is_wide { character.len_utf16() } else { 1 }
}

// The beginning of a text, up to a number of characters.
fn first_characters(text: &str, count: usize) -> &str {
    text.char_indices()
        .nth(count)
        .map_or(text, |(end, _)| &text[..end])
}

// A number for the path of an object.
fn identity(path: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    path.hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
mod test_suite;
