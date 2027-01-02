//! Finds what is new in a text that a browser writes again whole.
//!
//! In Chromium, any change in a text of a page is all of it that goes away and comes again. Without
//! this, a chat or an answer that grows would be said from its beginning with each new piece.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::time::{Duration, Instant};

use domain::{LiveChange, ObjectAddress, ReferenceObject};

use super::{Change, ChangedContent, sources::EMBEDDED};
use crate::waiting_speech::NoticeText as Phrase;

/// How many objects are followed at once.
const FOLLOWED: usize = 32;
/// How far apart the events of one change may come.
const SAME_CHANGE: Duration = Duration::from_millis(250);
/// A text that changes again this soon is still being written.
const STILL_WRITING: Duration = Duration::from_secs(2);
/// Nobody wants to hear so many bytes again because of some new words.
const LONG_TEXT: usize = 160;
/// The place of a part of a text, which is never its beginning.
const PART: i32 = -1;

/// What is new in each change of a batch: a part of its text, or nothing that is worth saying.
/// Without a range, the change is told as it came.
pub type NewParts = Vec<Option<Range<usize>>>;

/// The text that an object has just lost, without its words.
struct Removed {
    start: i32,
    bytes: usize,
    mark: u64,
    when: Instant,
}

/// How many parts of the same text may wait to be said.
const MOST_TOLD: usize = 8;

/// A text of which only a part was told.
struct Told {
    whole: Phrase,
    part: Phrase,
    when: Instant,
    /// Its page may not want to hear the text, and then it covers nothing.
    is_said: bool,
}

struct Followed {
    emitter: ObjectAddress,
    removed: Option<Removed>,
    /// When an object was last added inside it, and when one was last taken away.
    added: Option<Instant>,
    lost: Option<Instant>,
    /// When its text last came.
    came: Option<Instant>,
    /// From the oldest. Each one is said, or not, by itself.
    told: VecDeque<Box<Told>>,
}

/// The objects whose texts have changed lately.
#[derive(Default)]
pub struct Rewrites(VecDeque<Followed>);

impl Rewrites {
    /// Follows the changes of a batch, and tells what is new in each one.
    pub fn follow(&mut self, changes: &[Change<'_>], now: Instant) -> NewParts {
        // A new object may be told before or after the text that has its words.
        for &(emitter, kind, content) in changes {
            if matches!(content, ChangedContent::Child(_))
                && let Some(followed) = self.of(emitter)
            {
                let when = if kind == LiveChange::Addition {
                    &mut followed.added
                } else {
                    &mut followed.lost
                };
                *when = Some(now);
            }
        }
        let texts = changes.iter().map(|&change| self.follow_text(change, now));
        texts.collect()
    }

    // Note what a text loses, and tell what is new in the one that takes its place.
    fn follow_text(
        &mut self,
        (emitter, kind, content): Change<'_>,
        now: Instant,
    ) -> Option<Range<usize>> {
        let ChangedContent::Text(text, start) = content else {
            return None;
        };
        let followed = self.of(emitter)?;
        if kind == LiveChange::Text {
            let part = followed.new_part(text, start, now)?;
            if followed.told.len() == MOST_TOLD {
                followed.told.pop_front();
            }
            followed.told.push_back(Box::new(Told {
                whole: phrase_of(text),
                part: phrase_of(&text[part.clone()]),
                when: now,
                is_said: false,
            }));
            return Some(part);
        }
        followed.removed = Some(Removed {
            start,
            bytes: text.len(),
            mark: mark_of(text),
            when: now,
        });
        None
    }

    /// Forgets the words of the objects that are not surely public any more.
    pub fn keep_words_of(&mut self, is_public: impl Fn(ReferenceObject<'_>) -> bool) {
        for followed in &mut self.0 {
            if !followed.told.is_empty() && !is_public(followed.emitter.as_reference()) {
                followed.told.clear();
            }
        }
    }

    /// Notes that these words, which were new in the text of an object, were said.
    pub fn note_said(&mut self, emitter: ReferenceObject<'_>, words: &str) {
        let known = |followed: &&mut Followed| followed.emitter.as_reference() == emitter;
        let followed = self.0.iter_mut().find(known);
        let Some(followed) = followed else {
            return;
        };
        let mut waiting = followed.told.iter().filter(|told| !told.is_said);
        let is_only_one = waiting.next().is_some() && waiting.next().is_none();
        // the words of the objects inside the text may be among the ones that were said
        let unsaid = followed.told.iter_mut().filter(|told| !told.is_said);
        for told in unsaid.filter(|told| is_only_one || has_same_words(&told.part, words)) {
            told.is_said = true;
        }
    }

    /// Tells whether the words of an object that was added are those of its parent, of which only what
    /// was new was told.
    #[must_use]
    pub fn has_told(&self, parent: ReferenceObject<'_>, (words, added): (&str, Instant)) -> bool {
        let words = words.trim();
        let known = |followed: &&Followed| followed.emitter.as_reference() == parent;
        let followed = self.0.iter().find(known);
        let mut told = followed.iter().flat_map(|followed| &followed.told);
        told.any(|told| {
            let apart = told.when.max(added) - told.when.min(added);
            let is_covered = told.whole.as_str() == words || told.part.as_str().contains(words);
            told.is_said && apart < SAME_CHANGE && is_covered
        })
    }

    // The record of an object, which takes the place of the oldest one if it is new.
    fn of(&mut self, emitter: ReferenceObject<'_>) -> Option<&mut Followed> {
        let known = |followed: &Followed| followed.emitter.as_reference() == emitter;
        if let Some(index) = self.0.iter().position(known) {
            return self.0.get_mut(index);
        }
        let emitter = ObjectAddress::from_reference(emitter)?;
        if self.0.len() == FOLLOWED {
            self.0.pop_front();
        }
        self.0.push_back(Followed {
            emitter,
            removed: None,
            added: None,
            lost: None,
            came: None,
            told: VecDeque::new(),
        });
        self.0.back_mut()
    }
}

impl Followed {
    // The part of a text that the one before did not have, if the user does not need the rest again.
    fn new_part(&mut self, text: &str, start: i32, now: Instant) -> Option<Range<usize>> {
        let is_being_written = is_recent(self.came.replace(now), STILL_WRITING, now);
        let old = self.removed.take().filter(|old| {
            old.start == start
                && old.bytes < text.len()
                && is_recent(Some(old.when), SAME_CHANGE, now)
        })?;
        let (part, edge) = old.added_part(text)?;
        // The words of an object that takes the place of another one are not an addition.
        let has_more_objects =
            is_recent(self.added, SAME_CHANGE, now) && !is_recent(self.lost, SAME_CHANGE, now);
        let is_addition = is_being_written
            || has_more_objects
            || old.bytes > LONG_TEXT
            || is_line_break(text, edge);
        // Only spaces and stops are not worth saying, except before a number.
        if is_addition && part.start > 0 && text[part.clone()].chars().all(is_silent) {
            return Some(0..0);
        }
        with_whole_word(text, part).filter(|_| is_addition)
    }
}

impl Removed {
    // The part of a text that this one did not have, and the place where they meet.
    fn added_part(&self, text: &str) -> Option<(Range<usize>, usize)> {
        let first = text.len() - self.bytes;
        let is_old = |range: Range<usize>| text.get(range).is_some_and(|t| mark_of(t) == self.mark);
        if is_old(0..self.bytes) {
            Some((self.bytes..text.len(), self.bytes))
        } else {
            is_old(first..text.len()).then_some((0..first, first))
        }
    }
}

// Compare two texts without their spaces and the marks of their objects.
fn has_same_words(part: &Phrase, words: &str) -> bool {
    let letters = |text: &str| {
        let is_letter = |letter: &char| !letter.is_whitespace() && *letter != EMBEDDED;
        text.chars().filter(is_letter).collect::<String>()
    };
    letters(part.as_str()) == letters(words)
}

fn is_recent(when: Option<Instant>, limit: Duration, now: Instant) -> bool {
    when.is_some_and(|when| now.saturating_duration_since(when) < limit)
}

fn mark_of(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

// Cut a text as the ones that are read from an object, to compare them.
fn phrase_of(text: &str) -> Phrase {
    let mut phrase = Phrase::new();
    let _ = phrase.write_str(text.trim());
    phrase.drop_cut_word();
    phrase
}

// The letters at both sides of a place of a text.
fn around(text: &str, edge: usize) -> Option<(char, char)> {
    let (before, after) = text.split_at_checked(edge)?;
    before.chars().next_back().zip(after.chars().next())
}

// Tell whether another line, or another item of a list, begins at this place.
fn is_line_break(text: &str, edge: usize) -> bool {
    around(text, edge)
        .is_some_and(|(before, after)| before == '\n' || matches!(after, '\n' | '\u{2022}'))
}

// Tell whether two letters belong to the same word or number. The items of a list may come without a
// space.
fn is_same_word((before, after): (char, char)) -> bool {
    before.is_numeric() && (after.is_numeric() || ".,:/%°".contains(after))
        || after.is_numeric() && "+-−.,:/$€#".contains(before)
        || before.is_alphabetic() && after.is_lowercase()
        || before.is_uppercase() && after.is_uppercase()
}

// A piece of an answer may end in the middle of a word, which is said whole with the next one. What
// changes the beginning of a number or of a word changes all of it.
fn with_whole_word(text: &str, part: Range<usize>) -> Option<Range<usize>> {
    let is_first = part.start == 0;
    let edge = if is_first { part.end } else { part.start };
    if !around(text, edge).is_some_and(is_same_word) {
        return Some(part);
    }
    if is_first {
        return None;
    }
    let space = text[..edge].rfind(char::is_whitespace);
    let start = space.map_or(0, |space| text.ceil_char_boundary(space + 1));
    Some(start..part.end)
}

// Tell whether a letter only separates words.
fn is_silent(letter: char) -> bool {
    letter.is_whitespace() || ".,;:!?¡¿…'\"()[]{}«»“”•·-–—_*`".contains(letter)
}

/// Leaves in each change only what is new, and leaves out those that have nothing.
#[must_use]
pub fn new_changes<'a>(changes: &[Change<'a>], parts: &NewParts) -> Vec<Change<'a>> {
    let changes = changes.iter().zip(parts);
    changes
        .filter_map(|(&change, part)| new_part(change, part.as_ref()))
        .collect()
}

fn new_part<'a>(change: Change<'a>, part: Option<&Range<usize>>) -> Option<Change<'a>> {
    let Some(part) = part else {
        return Some(change);
    };
    let (emitter, kind, ChangedContent::Text(text, _)) = change else {
        return None;
    };
    let words = text.get(part.clone()).filter(|words| !words.is_empty())?;
    Some((emitter, kind, ChangedContent::Text(words, PART)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const EMITTER: ReferenceObject<'static> = ReferenceObject {
        sender: ":1.7",
        path: "/log",
    };

    // What is said of a text that takes the place of another one, perhaps with a new object.
    fn said(rewrites: &mut Rewrites, old: &str, new: &str, now: Instant) -> Option<String> {
        let text = |kind, text| (EMITTER, kind, ChangedContent::Text(text, 0));
        rewrites.follow(&[text(LiveChange::Removal, old)], now);
        let written = text(LiveChange::Text, new);
        let parts = rewrites.follow(&[written], now);
        match new_part(written, parts[0].as_ref())? {
            (_, _, ChangedContent::Text(words, _)) => Some(words.trim().to_owned()),
            _ => None,
        }
    }

    // An answer comes in pieces that cut its words.
    #[test]
    fn a_text_that_grows_is_not_said_again() {
        let mut rewrites = Rewrites::default();
        let mut now = Instant::now();
        let mut old = String::new();
        let mut heard = Vec::new();
        for piece in ["El tre", "n sale", " a las 1", "0", ".", " Hay lugar"] {
            let new = format!("{old}{piece}");
            heard.extend(said(&mut rewrites, &old, &new, now));
            old = new;
            now += Duration::from_millis(300);
        }
        assert_eq!(heard, ["El tre", "tren sale", "a las 1", "10", "Hay lugar"]);
    }

    // A text that is changed from time to time is said whole, except when it is a list of lines.
    #[test]
    fn a_short_text_is_said_whole_and_a_list_is_not() {
        let start = Instant::now();
        let long = "Ana: hola. ".repeat(20);
        let longer = format!("{long}Luis: chau.");
        for (old, new, expected) in [
            ("Quedan 1", "Quedan 10", "Quedan 10"),
            ("Quedan 10", "Quedan 10 lugares", "Quedan 10 lugares"),
            ("Quedan 1", "Quedan 2", "Quedan 2"),
            ("Uno\n", "Uno\nDos\n", "Dos"),
            ("• Uno", "• Uno• Dos", "• Dos"),
            (&long, &longer, "Luis: chau."),
        ] {
            let mut rewrites = Rewrites::default();
            assert_eq!(said(&mut rewrites, old, new, start).unwrap(), expected);
        }
    }

    // The items of a list without marks come together, and the newest one may go first.
    #[test]
    fn a_new_object_brings_only_its_words() {
        let now = Instant::now();
        for (old, new, expected) in [
            ("Uno", "UnoDos", "Dos"),
            ("Uno", "DosUno", "Dos"),
            ("Uno", "Uno.", ""),
        ] {
            let mut rewrites = Rewrites::default();
            let child = |kind| (EMITTER, kind, ChangedContent::Child(EMITTER));
            rewrites.follow(&[child(LiveChange::Addition)], now);
            let words = said(&mut rewrites, old, new, now).unwrap_or_default();
            assert_eq!(words, expected, "{old} {new}");
            // one that takes the place of another object is told whole
            let mut rewrites = Rewrites::default();
            let both = [LiveChange::Removal, LiveChange::Addition].map(child);
            rewrites.follow(&both, now);
            assert_eq!(said(&mut rewrites, old, new, now).unwrap(), new);
        }
    }

    // The new object of a text that grows has all its words, or only the new ones. Another object that
    // comes a moment later has words of its own.
    #[test]
    fn a_new_object_does_not_repeat_its_parent() {
        let now = Instant::now();
        let mut rewrites = Rewrites::default();
        let text = |kind, text| (EMITTER, kind, ChangedContent::Text(text, 0));
        let line = [
            text(LiveChange::Removal, "One\n"),
            text(LiveChange::Text, "One\nTwo"),
        ];
        let parts = rewrites.follow(&line, now);
        assert_eq!(new_changes(&line, &parts).len(), 2);
        // its page may not want to hear the text, and then only the object is said
        assert!(!rewrites.has_told(EMITTER, ("Two", now)));
        rewrites.note_said(EMITTER, "Two");
        let soon = now + Duration::from_millis(100);
        for (words, when, expected) in [
            ("One\nTwo", now, true),
            ("Two", soon, true),
            ("Three", soon, false),
            ("Two", now + SAME_CHANGE, false),
        ] {
            assert_eq!(
                rewrites.has_told(EMITTER, (words, when)),
                expected,
                "{words}"
            );
        }
        let other = ReferenceObject {
            path: "/other",
            ..EMITTER
        };
        assert!(!rewrites.has_told(other, ("Two", now)));
    }

    // Two lines come together, and the voice takes only the first one.
    #[test]
    fn a_line_that_nobody_took_is_not_told() {
        let now = Instant::now();
        let text = |kind, text| (EMITTER, kind, ChangedContent::Text(text, 0));
        let lines = [
            text(LiveChange::Removal, "One"),
            text(LiveChange::Text, "One\nTwo"),
            text(LiveChange::Removal, "One\nTwo"),
            text(LiveChange::Text, "One\nTwo\nThree"),
        ];
        let mut rewrites = Rewrites::default();
        rewrites.follow(&lines, now);
        rewrites.note_said(EMITTER, "Two");
        let has_told = |rewrites: &Rewrites, words| rewrites.has_told(EMITTER, (words, now));
        assert!(has_told(&rewrites, "Two") && !has_told(&rewrites, "Three"));
        rewrites.note_said(EMITTER, "Three");
        assert!(has_told(&rewrites, "Three"));
    }

    // The words of an object that may be a password now are not kept.
    #[test]
    fn words_that_are_not_public_are_forgotten() {
        let now = Instant::now();
        for is_public in [true, false] {
            let mut rewrites = Rewrites::default();
            let long = "Una línea. ".repeat(20);
            said(&mut rewrites, &long, &format!("{long}Dos."), now).unwrap();
            rewrites.note_said(EMITTER, "Dos.");
            rewrites.keep_words_of(|emitter| is_public && emitter == EMITTER);
            assert_eq!(rewrites.has_told(EMITTER, ("Dos.", now)), is_public);
        }
    }

    // A sign or a digit at any side of a number changes all of it.
    #[test]
    fn a_number_is_said_whole() {
        for (old, new, expected) in [
            ("12", "-12", "-12"),
            ("12", "312", "312"),
            ("Total 3", "Total 3,5", "3,5"),
            ("Total 1.234", "Total 1.2345", "1.2345"),
            ("12\n", "Nuevo\n12\n", "Nuevo"),
        ] {
            let now = Instant::now();
            let mut rewrites = Rewrites::default();
            rewrites.follow(
                &[(EMITTER, LiveChange::Text, ChangedContent::Text(old, 0))],
                now,
            );
            let soon = now + Duration::from_millis(300);
            assert_eq!(said(&mut rewrites, old, new, soon).unwrap(), expected);
        }
    }

    // Another object, or an old change, says nothing about a text.
    #[test]
    fn only_the_text_that_was_there_is_left_out() {
        let now = Instant::now();
        let later = now + SAME_CHANGE;
        let old = "Uno\n";
        let removal = (EMITTER, LiveChange::Removal, ChangedContent::Text(old, 0));
        let text = |path, start| {
            let emitter = ReferenceObject { path, ..EMITTER };
            let content = ChangedContent::Text("Uno\nDos", start);
            (emitter, LiveChange::Text, content)
        };
        for (written, when, expected) in [
            (text("/log", 0), now, Some(4..7)),
            (text("/log", 3), now, None),
            (text("/other", 0), now, None),
            (text("/log", 0), later, None),
        ] {
            let mut rewrites = Rewrites::default();
            rewrites.follow(&[removal], now);
            assert_eq!(rewrites.follow(&[written], when), [expected]);
        }
    }
}
