//! Gathers the keys and insertions that arrive over different connections.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use super::relations::Destination;
use super::text_cursor::Author;

mod dead_key;
mod field;
mod late_letters;
pub(super) use dead_key::is_dead_key;
pub(super) use field::Field;
pub(super) mod piece;
mod replacement;
pub(super) use replacement::TextEvent;
mod typed_over;

const CAPACITY: usize = 31;
/// How long a key waits for its letter. A browser in an old computer takes more than a second.
pub(super) const VALIDITY: Duration = Duration::from_secs(3);
const REPEATED: Duration = Duration::from_millis(50);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Insertion {
    pub hour: Instant,
    pub character: Option<char>,
    pub item_position: i32,
    beginning_replacement_ns: Option<u64>,
}

#[derive(Clone, Copy)]
struct KeyEcho {
    character: char,
    composed: Option<char>,
    cause: u32,
    hour: Instant,
    arrival_ns: Option<u64>,
    /// The key may be for the next focus: the reader knew that the field of now is public.
    travels: bool,
}

pub(super) struct EchoVerified {
    pub character: char,
    pub cause: u32,
    pub hour: Instant,
    /// Where the character is, in the text of its source.
    pub item_position: i32,
    pub source: Destination,
}

/// What an object inserted.
struct Written {
    author: Author,
    source: Destination,
    insertion: Insertion,
    /// The same change, if it wrote a whole text again with one character more.
    rewrite: Option<Insertion>,
}

impl Written {
    // Find the key that explains this change, and how. The character that is new in a whole text
    // belongs to its key before any other key takes the first letter of that text.
    fn explained_by(&self, keys: &VecDeque<KeyEcho>) -> Option<(usize, Insertion)> {
        [self.rewrite, Some(self.insertion)]
            .into_iter()
            .flatten()
            .find_map(|insertion| {
                let index = keys.iter().position(|key| confirms(&insertion, key))?;
                Some((index, insertion))
            })
    }
}

pub(super) struct EchoConfirmed {
    pub(super) piece: piece::EchoOfFragment,
    keycaps: VecDeque<KeyEcho>,
    pub(super) dead_key: dead_key::DeadKey,
    insertions: VecDeque<Written>,
    erasure_complete: Option<replacement::ErasureComplete>,
    over: typed_over::TypedOver,
    late: late_letters::LateLetters,
    keys_discarded: u32,
    insertions_without_key: u32,
}

impl EchoConfirmed {
    pub(super) fn new_item() -> Self {
        Self {
            piece: piece::EchoOfFragment::new_item(),
            keycaps: VecDeque::with_capacity(CAPACITY),
            dead_key: dead_key::DeadKey::default(),
            insertions: VecDeque::with_capacity(CAPACITY),
            erasure_complete: None,
            over: typed_over::TypedOver::new_item(),
            late: late_letters::LateLetters::default(),
            keys_discarded: 0,
            insertions_without_key: 0,
        }
    }

    pub(super) fn save_key(
        &mut self,
        character: char,
        cause: u32,
        hour: Instant,
        arrival_ns: Option<u64>,
    ) {
        // a key that waited too long is not kept in memory
        self.keycaps
            .retain(|key| hour.saturating_duration_since(key.hour) <= VALIDITY);
        if self.keycaps.len() == CAPACITY {
            self.keycaps.pop_front();
            self.keys_discarded += 1;
        }
        self.keycaps.push_back(KeyEcho {
            character,
            composed: self.dead_key.take_composed(character),
            cause,
            hour,
            arrival_ns,
            travels: false,
        });
    }

    // The last key may write in the next focus, if the application is still moving to it.
    pub(super) fn let_last_key_travel(&mut self) {
        if let Some(key) = self.keycaps.back_mut() {
            key.travels = true;
        }
    }

    // The focus is another one: only the keys that may be for it stay.
    pub(super) fn move_to_new_focus(&mut self) {
        self.insertions.clear();
        self.erasure_complete = None;
        self.over.forget();
        self.late = late_letters::LateLetters::default();
        self.keycaps.retain(|key| key.travels);
    }

    pub(super) fn save_change(
        &mut self,
        input_event: TextEvent<'_>,
        author: Author,
        (hour, time_ns): (Instant, u64),
    ) {
        let Some(source) = Destination::desde(input_event.object) else {
            return;
        };
        let erasure = &mut self.erasure_complete;
        if let Some((insertion, rewrite)) =
            replacement::read_change(erasure, input_event, hour, time_ns)
        {
            self.save_written(Written {
                author,
                source,
                insertion,
                rewrite,
            });
        }
    }

    pub(super) fn has_letters(&self) -> bool {
        !self.keycaps.is_empty() || self.late.held.is_some()
    }

    // Drop the keys that nothing can confirm any more. A burst of events may still be behind them.
    pub(super) fn forget_old_keys(&mut self, now: Instant) {
        self.keycaps
            .retain(|key| now.saturating_duration_since(key.hour) <= VALIDITY * 2);
    }

    // The object that wrote is known: its insertions stay, or go away.
    pub(super) fn settle_author(&mut self, writer: usize, allowed: bool) {
        self.insertions
            .retain_mut(|written| written.author.settle(writer, allowed));
    }

    #[cfg(test)]
    fn save_insertion(&mut self, insertion: Insertion) {
        self.save_written(Written {
            author: Author::Known,
            source: Destination::new_item(),
            insertion,
            rewrite: None,
        });
    }

    fn save_written(&mut self, written: Written) {
        // Two objects that write the same are not a repetition: one of them may have to stay quiet.
        if self.insertions.back().is_some_and(|last| {
            last.source == written.source && repeats(&last.insertion, &written.insertion)
        }) {
            return;
        }
        if self.insertions.len() == CAPACITY {
            self.insertions.pop_front();
            self.insertions_without_key += 1;
        }
        self.insertions.push_back(written);
    }

    pub(super) fn there_is_pairs(&self) -> bool {
        self.late.held.is_some() || (!self.keycaps.is_empty() && !self.insertions.is_empty())
    }

    pub(super) fn record(&mut self, currently: Instant) -> Option<EchoVerified> {
        if let Some(held) = self.late.held.take() {
            return Some(held);
        }
        let Some((index_insertion, index_key, insertion)) = self.find_pair() else {
            self.expire(currently);
            return None;
        };
        drop(self.keycaps.drain(..index_key));
        drop(self.insertions.drain(..index_insertion));
        self.keys_discarded += u32::try_from(index_key).unwrap_or_default();
        self.insertions_without_key += u32::try_from(index_insertion).unwrap_or_default();
        let key_button = self.keycaps.pop_front()?;
        let written = self.insertions.pop_front()?;
        self.over.forget();
        Some(EchoVerified {
            character: insertion.character.unwrap_or(key_button.character),
            cause: key_button.cause,
            hour: insertion.hour,
            item_position: insertion.item_position,
            source: written.source,
        })
    }

    // Compares arrival times before discarding a pair that was handled late.
    fn find_pair(&self) -> Option<(usize, usize, Insertion)> {
        self.insertions
            .iter()
            .enumerate()
            .filter(|(_, written)| written.author == Author::Known)
            .find_map(|(index_insertion, written)| {
                let (index_key, insertion) = written.explained_by(&self.keycaps)?;
                Some((index_insertion, index_key, insertion))
            })
    }

    fn expire(&mut self, currently: Instant) {
        while self.keycaps.front().is_some_and(|key_button| {
            currently.saturating_duration_since(key_button.hour) > VALIDITY
        }) {
            self.keycaps.pop_front();
            self.keys_discarded += 1;
        }
        while self.insertions.front().is_some_and(|written| {
            currently.saturating_duration_since(written.insertion.hour) > VALIDITY
        }) {
            self.insertions.pop_front();
            self.insertions_without_key += 1;
        }
    }

    pub(super) fn discard_item(&mut self) {
        self.dead_key = dead_key::DeadKey::default();
        self.keycaps.clear();
        self.insertions.clear();
        self.erasure_complete = None;
        self.over.forget();
        self.late = late_letters::LateLetters::default();
    }

    // What was refused before does not count for the letter that is tried now.
    pub(super) const fn forget_refusal(&mut self) {
        self.late.refused = None;
    }

    // Tell whether the voice had no room for what was tried last.
    pub(super) const fn take_refusal(&mut self) -> bool {
        self.late.refused.take().is_some()
    }

    // Keep a letter that the voice had no room for, and tell whether it was so.
    pub(super) fn hold_refused(&mut self, echo: EchoVerified) -> bool {
        self.late.hold_refused(echo)
    }

    pub(super) fn take_discarded(&mut self) -> (u32, u32) {
        (
            std::mem::take(&mut self.keys_discarded),
            std::mem::take(&mut self.insertions_without_key),
        )
    }
}

// The same insertion delivered twice in a moment counts once.
fn repeats(last: &Insertion, new_item: &Insertion) -> bool {
    new_item.hour.saturating_duration_since(last.hour) <= REPEATED
        && Insertion {
            hour: last.hour,
            ..*new_item
        } == *last
}

fn confirms(insertion: &Insertion, key_button: &KeyEcho) -> bool {
    let earlier = insertion.hour.min(key_button.hour);
    let later = insertion.hour.max(key_button.hour);
    later.duration_since(earlier) <= VALIDITY
        && insertion
            .character
            .is_none_or(|c| c == key_button.character || Some(c) == key_button.composed)
        && insertion
            .beginning_replacement_ns
            .is_none_or(|startup_state| {
                key_button
                    .arrival_ns
                    .and_then(|arrival| startup_state.checked_sub(arrival))
                    .is_some_and(|wait_delay| u128::from(wait_delay) <= VALIDITY.as_nanos())
            })
}

#[cfg(test)]
mod test_suite {
    use std::time::{Duration, Instant};

    use infrastructure_atspi::input_event::{ChangeText, ReferenceObject};

    use super::{Author, EchoConfirmed, EchoVerified, Insertion, TextEvent, VALIDITY};

    // A change of the whole text of an object, from its beginning.
    fn change<'a>(file_path: &'a str, change: ChangeText, text: &'a str) -> TextEvent<'a> {
        TextEvent {
            object: ReferenceObject {
                sender: ":1.7",
                file_path,
            },
            change: Some(change),
            text: Some(text),
            start: 0,
            length: i32::try_from(text.chars().count()).unwrap(),
        }
    }

    fn said(echo: Option<EchoVerified>) -> Option<(char, i32, String)> {
        let echo = echo?;
        let file_path = echo.source.reference().file_path.to_owned();
        Some((echo.character, echo.item_position, file_path))
    }

    // Two objects write the same letter at once, and the first one turns out to be a password.
    #[test]
    fn a_forbidden_writer_does_not_silence_another_one() {
        let now = Instant::now();
        let mut echo = EchoConfirmed::new_item();
        echo.save_key('a', 1, now, None);
        let letter = |file_path| change(file_path, ChangeText::Insertion, "a");
        echo.save_change(letter("/password"), Author::Unknown(0), (now, 0));
        echo.save_change(letter("/paragraph"), Author::Known, (now, 0));
        // the same object repeats its own event
        echo.save_change(letter("/paragraph"), Author::Known, (now, 0));
        echo.settle_author(0, false);
        assert_eq!(
            said(echo.record(now)),
            Some(('a', 0, "/paragraph".to_owned()))
        );
        assert!(echo.insertions.is_empty());
    }

    // A letter typed while the application opens another field is said when that field writes it.
    #[test]
    fn a_letter_typed_before_the_focus_arrives_is_not_lost() {
        let now = Instant::now();
        let mut echo = EchoConfirmed::new_item();
        echo.save_key('q', 1, now, None);
        echo.save_key('l', 2, now, None);
        echo.let_last_key_travel();
        echo.move_to_new_focus();
        // the first key was typed where the reader did not know if it was secret
        for letter in ["q", "l"] {
            echo.save_change(
                change("/bar", ChangeText::Insertion, letter),
                Author::Known,
                (now, 0),
            );
        }
        assert_eq!(said(echo.record(now)).map(|(letter, ..)| letter), Some('l'));
        assert!(echo.record(now).is_none());
    }

    // A key without its letter leaves the memory by itself.
    #[test]
    fn a_key_that_wrote_nothing_is_forgotten() {
        let now = Instant::now();
        let mut echo = EchoConfirmed::new_item();
        echo.save_key('a', 1, now, None);
        echo.forget_old_keys(now + VALIDITY);
        assert!(echo.has_letters());
        echo.forget_old_keys(now + VALIDITY * 3);
        assert!(!echo.has_letters());
    }

    // A slow application writes its whole text again long after the key.
    #[test]
    fn a_slow_rewrite_still_confirms_its_letter() {
        let now = Instant::now();
        let mut echo = EchoConfirmed::new_item();
        echo.save_key('x', 1, now, Some(0));
        for (kind, text, ns) in [
            (ChangeText::Deletion, "ab", 700_000_000),
            (ChangeText::Insertion, "abx", 700_000_020),
        ] {
            echo.save_change(change("/field", kind, text), Author::Known, (now, ns));
        }
        assert_eq!(said(echo.record(now)).map(|(letter, ..)| letter), Some('x'));
    }

    // A field that writes its whole text again confirms the letter that is new in it.
    #[test]
    fn a_field_written_again_confirms_its_new_letter() {
        let now = Instant::now();
        let written = |key, eraser, before, after| {
            let mut echo = EchoConfirmed::new_item();
            echo.save_key(key, 1, now, Some(0));
            echo.save_change(
                change(eraser, ChangeText::Deletion, before),
                Author::Known,
                (now, 10),
            );
            echo.save_change(
                change("/field", ChangeText::Insertion, after),
                Author::Known,
                (now, 20),
            );
            said(echo.record(now)).map(|(letter, place, _)| (letter, place))
        };
        assert_eq!(written('x', "/field", "ab", "abx"), Some(('x', 2)));
        assert_eq!(written('a', "/field", "ab", "aba"), Some(('a', 2)));
        // a proposal takes the place of another one, and the letter is the first
        assert_eq!(
            written('g', "/field", "gmail.co", "gmail.com"),
            Some(('g', 0))
        );
        // a key that wrote nothing does not take the letter of the next one
        let mut echo = EchoConfirmed::new_item();
        let typed = now + Duration::from_millis(500);
        echo.save_key('a', 1, now, Some(0));
        echo.save_key('x', 2, typed, Some(500_000_000));
        for (kind, text, hour) in [
            (ChangeText::Deletion, "ab", 500_000_010),
            (ChangeText::Insertion, "abx", 500_000_020),
        ] {
            echo.save_change(change("/field", kind, text), Author::Known, (typed, hour));
        }
        let confirmed = echo.record(typed).unwrap();
        assert_eq!(
            (
                confirmed.character,
                confirmed.cause,
                confirmed.item_position
            ),
            ('x', 2, 2)
        );
        assert!(echo.record(typed).is_none());
        // what another object removed says nothing of this one
        assert_eq!(written('x', "/other", "ab", "abx"), None);
    }

    // Only a pending dead key permits an accented insertion to confirm a base key.
    #[test]
    fn confirms_the_inserted_accented_character() {
        use infrastructure_wayland::keyboard::EventKeyboard;

        let now = Instant::now();
        let mut echo = EchoConfirmed::new_item();
        let insertion = || Insertion {
            hour: now,
            character: Some('á'),
            item_position: 1,
            beginning_replacement_ns: None,
        };
        echo.save_key('a', 1, now, None);
        echo.save_insertion(insertion());
        assert!(echo.record(now).is_none());
        echo.discard_item();
        echo.dead_key.observe(
            EventKeyboard {
                released_resource: false,
                current_status: 0,
                symbol: 0xfe51,
                unichar: 0,
                source_code: 0,
            },
            false,
        );
        echo.save_key('a', 2, now, None);
        echo.save_insertion(insertion());
        assert_eq!(
            echo.record(now).map(|echo| (echo.character, echo.cause)),
            Some(('á', 2))
        );
        assert!(echo.dead_key.take_composed('a').is_none());
    }

    #[test]
    fn two_connections_can_deliver_insert_before_other_events() {
        let currently = Instant::now();
        let mut reverberation = EchoConfirmed::new_item();
        reverberation.save_insertion(Insertion {
            hour: currently,
            character: Some('w'),
            item_position: 1,
            beginning_replacement_ns: None,
        });
        assert!(reverberation.record(currently).is_none());
        reverberation.save_key('w', 1, currently, None);
        assert_eq!(
            reverberation
                .record(currently)
                .map(|reverberation| reverberation.cause),
            Some(1)
        );
    }

    // A repeated insertion confirms one key and leaves the next key to its own insertion.
    #[test]
    fn repeated_insertion_confirms_a_single_key() {
        let currently = Instant::now();
        let mut reverberation = EchoConfirmed::new_item();
        let typed = |character, item_position| Insertion {
            hour: currently,
            character: Some(character),
            item_position,
            beginning_replacement_ns: None,
        };
        reverberation.save_key('a', 1, currently, None);
        reverberation.save_insertion(typed('a', 0));
        reverberation.save_insertion(typed('a', 0));
        assert_eq!(
            reverberation.record(currently).map(|echo| echo.cause),
            Some(1)
        );
        reverberation.save_key('a', 2, currently, None);
        assert!(reverberation.record(currently).is_none());
        reverberation.save_insertion(typed('a', 1));
        assert_eq!(
            reverberation
                .record(currently)
                .map(|echo| (echo.cause, echo.item_position)),
            Some((2, 1))
        );
    }

    // An insertion that waited behind a burst still confirms its key on the clock of the events.
    #[test]
    fn insertion_behind_a_burst_confirms_on_the_events_clock() {
        let received = Instant::now();
        let key_hour = received + Duration::from_millis(8);
        let mut reverberation = EchoConfirmed::new_item();
        reverberation.save_key('e', 6, key_hour, None);
        reverberation.save_insertion(Insertion {
            hour: received,
            character: Some('e'),
            item_position: 3,
            beginning_replacement_ns: None,
        });
        assert_eq!(
            reverberation
                .record(received + VALIDITY + Duration::from_millis(160))
                .map(|echo| echo.cause),
            Some(6)
        );
        reverberation.save_key('n', 7, key_hour, None);
        assert!(
            reverberation
                .record(key_hour + VALIDITY + Duration::from_millis(1))
                .is_none()
        );
        assert_eq!(reverberation.take_discarded(), (1, 0));
    }

    #[test]
    fn key_without_insert_does_not_shift_next_echo() {
        let currently = Instant::now();
        let mut reverberation = EchoConfirmed::new_item();
        reverberation.save_key('q', 1, currently, None);
        reverberation.save_insertion(Insertion {
            hour: currently,
            character: Some('w'),
            item_position: 1,
            beginning_replacement_ns: None,
        });
        assert!(reverberation.record(currently).is_none());
        reverberation.save_key('w', 2, currently, None);
        assert_eq!(
            reverberation
                .record(currently)
                .map(|reverberation| reverberation.character),
            Some('w')
        );
        assert_eq!(reverberation.take_discarded(), (1, 0));
    }

    #[test]
    fn expired_insert_does_not_confirm_another_key() {
        let before = Instant::now();
        let currently = before + VALIDITY + Duration::from_millis(1);
        let mut reverberation = EchoConfirmed::new_item();
        reverberation.save_insertion(Insertion {
            hour: before,
            character: Some('c'),
            item_position: 1,
            beginning_replacement_ns: None,
        });
        reverberation.save_key('c', 2, currently, None);
        assert!(reverberation.record(currently).is_none());
        assert_eq!(reverberation.take_discarded(), (0, 1));
    }

    #[test]
    fn replacement_confirms_only_key_before_deletion() {
        let currently = Instant::now();
        let mut reverberation = EchoConfirmed::new_item();
        reverberation.save_key('b', 1, currently, Some(210));
        reverberation.save_insertion(Insertion {
            hour: currently,
            character: Some('b'),
            item_position: 2,
            beginning_replacement_ns: Some(200),
        });
        assert!(reverberation.record(currently).is_none());
        reverberation.save_key('b', 2, currently, Some(180));
        assert_eq!(
            reverberation
                .record(currently)
                .map(|reverberation| reverberation.cause),
            Some(2)
        );
    }

    #[test]
    fn empty_insertion_preserves_key_order() {
        let currently = Instant::now();
        let mut reverberation = EchoConfirmed::new_item();
        reverberation.save_key('q', 1, currently, None);
        reverberation.save_key('w', 2, currently, None);
        reverberation.save_insertion(Insertion {
            hour: currently,
            character: None,
            item_position: 1,
            beginning_replacement_ns: None,
        });
        assert_eq!(
            reverberation
                .record(currently)
                .map(|reverberation| reverberation.cause),
            Some(1)
        );
        assert_eq!(reverberation.take_discarded(), (0, 0));
    }
}
