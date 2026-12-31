//! character echo: speaking what the user types in an editable field.
//!
//! two modes. In `immediate` the character goes out as soon as the input thread delivers the key;
//! in `confirmed` it goes out when the `object:text-changed:insert` event of the focused object
//! arrives. the two paths are exclusive, so a character is not said twice. there is never echo in a
//! password field. the character travels in a fixed buffer and the waiting queue is a preallocated
//! array: the path does not reserve memory.

use crate::LoopError;
use std::time::Instant;

use application_layer::{
    SpeechRefusal,
    keyboard_port::ReceivedKey,
    known_objects::{
        privacy::{allows_provider_text, is_known_object, may_be_secret},
        text_field::{Field, character_of_echo},
    },
    marks::StageEcho,
    queries::EventBatch,
    typed_letters::ConfirmedLetter,
};
use domain::{EchoMode, Happening, ObjectAddress, ReferenceObject};
use messages::write_character_in;

use super::ReaderLoop;
use super::confirmed_echo::change_of;
use super::text_cursor::event_in_focus;

impl ReaderLoop {
    // Tell whether an object that wrote something may be secret by now.
    pub(super) fn may_hide(&self, source: &ObjectAddress) -> bool {
        let mirror = self.desk.live.service_ref().mirror();
        let source = source.as_reference();
        mirror
            .id_of(source.sender, source.path)
            .is_some_and(|object| may_be_secret(mirror, object))
    }

    // Tell whether the text that "say all" reads now can be said.
    pub(super) fn reading_source_allowed(&self) -> bool {
        self.commands.say_all.as_ref().is_some_and(|reading| {
            let source = reading.course.object().as_reference();
            allows_provider_text(self.desk.live.service_ref().mirror(), source)
        })
    }

    /// a key's character is spoken or saved to confirm. it is called by the input thread's drain,
    /// after adopting that key's cut.
    pub(super) fn echo_of_key(&mut self, input_event: &ReceivedKey) -> Result<(), LoopError> {
        if self.writing.mode == EchoMode::No
            || super::confirmed_echo::is_dead_key(input_event.key.symbol)
        {
            return Ok(());
        }
        let Some(character) = character_of_echo(
            input_event.key.character(),
            input_event.key.current_status,
            self.writing.mode,
        ) else {
            return Ok(());
        };
        let field = self.field_of_echo();
        if field == Field::Password {
            // marked only once, without counting keys: the number would reveal the length
            self.counters.echoes_in_password = 1;
        }
        let immediate = self.writing.mode == EchoMode::Immediate;
        if !field.keeps_key() || (immediate && field != Field::Open) {
            return Ok(());
        }
        // a key that writes nothing here still belongs to what it brings
        let key = self.desk.causes.last_key();
        let cause = if field == Field::Open {
            self.desk.causes.claim_last()
        } else {
            key.map_or(0, |key_button| key_button.cause)
        };
        if immediate {
            return self.say_echo_at_once(character, cause);
        }
        let arrival = key.map(|key_button| key_button.arrival_ns);
        let travels = field.lets_key_travel();
        self.writing
            .confirmed
            .save_key((character, cause), Instant::now(), (arrival, travels));
        Ok(())
    }

    // Say the character without waiting for the application, unless the key may be a password for a
    // field or a window that the reader has not seen yet.
    fn say_echo_at_once(&mut self, character: char, cause: u32) -> Result<(), LoopError> {
        if self.focus_current().is_none() {
            return Ok(());
        }
        self.writing.confirmed.forget_refusal();
        self.say_echo(character, cause)?;
        self.keep_refused_echo(None);
        Ok(())
    }

    /// Confirms the character once the key and its insertion have arrived.
    pub(super) fn say_echo_confirmed(&mut self) -> Result<(), LoopError> {
        self.forget_old_letters();
        if !self.settle_writers() {
            return Ok(());
        }
        self.advance_letter_typed_over()?;
        if !self.writing.confirmed.has_work() {
            return Ok(());
        }
        match self.field_of_echo() {
            Field::Open => {}
            // the letters wait until the reader knows the field
            Field::Unknown => return Ok(()),
            Field::Elsewhere | Field::Closed | Field::Password => {
                self.discard_echo_pending();
                return Ok(());
            }
        }
        // behind a burst of events the keys age with the events, not with the clock
        let currently = self.events.backlog_clock().unwrap_or_else(Instant::now);
        while let Some(reverberation) = self.writing.confirmed.take_next(currently) {
            self.writing.confirmed.forget_refusal();
            self.say_verified_echo(&reverberation)?;
            if self.writing.confirmed.hold_refused(&reverberation) {
                break;
            }
        }
        self.ask_letter_typed_over();
        let lost = std::mem::take(&mut self.writing.confirmed.letters.lost);
        self.counters.echoes_discarded += lost.keys;
        self.counters.echoes_without_key += lost.insertions;
        Ok(())
    }

    // No key stays in memory longer than it may be said, nor in a field that is a password.
    fn forget_old_letters(&mut self) {
        if !self.writing.confirmed.has_letters() {
            return;
        }
        if matches!(self.field_of_echo(), Field::Closed | Field::Password) {
            self.discard_echo_pending();
        } else {
            self.writing
                .confirmed
                .letters
                .forget_old_keys(Instant::now());
        }
    }

    // Say the character that the application wrote, or ask for the word or sentence that it ends.
    pub(super) fn say_verified_echo(
        &mut self,
        reverberation: &ConfirmedLetter,
    ) -> Result<(), LoopError> {
        // the text may have become a password since it was written
        let mirror = self.desk.live.service_ref().mirror();
        let source = reverberation.source.as_reference();
        if is_known_object(mirror, source) && !allows_provider_text(mirror, source) {
            return Ok(());
        }
        let hour = self.desk.marker.nanos_of(reverberation.hour);
        self.desk.marker.mark_number_in(
            StageEcho::TextInserted.number(),
            reverberation.cause,
            hour,
        );
        if self.writing.mode == EchoMode::ConfirmedItem {
            return self.say_echo(reverberation.character, reverberation.cause);
        }
        self.request_echo_of_fragment(reverberation);
        Ok(())
    }

    /// sends the character to the voice, named as in the cursor announcement, and arms its
    /// first-audible-frame mark. it arms it before synthesizing, like the focus: the callback that
    /// sees the cause already sees the new generation.
    pub(super) fn say_echo(&mut self, character: char, cause: u32) -> Result<(), LoopError> {
        self.desk.phrase.clear();
        // the fixed buffer never returns an error
        let _ = write_character_in(&mut self.desk.phrase, character, self.desk.language);
        self.say_echo_phrase(cause, Some(character))
    }

    /// says what is already armed in the echo buffer and marks its order to the voice.
    pub(super) fn say_echo_phrase(
        &mut self,
        cause: u32,
        character: Option<char>,
    ) -> Result<(), LoopError> {
        let follows = character.is_some() && self.goes_after_last_letter(cause);
        self.order_echo(cause, character, follows)
    }

    // Give the armed echo to the voice.
    pub(super) fn order_echo(
        &mut self,
        cause: u32,
        character: Option<char>,
        follows: bool,
    ) -> Result<(), LoopError> {
        if !follows {
            self.writing.notice.assemble(cause);
        }
        self.voice.assign_cause(cause);
        let ordered = if follows {
            self.voice.keep_going(self.desk.phrase.as_str())
        } else {
            self.voice.say_echo(self.desk.phrase.as_str(), character)
        };
        match ordered {
            Ok(()) => {
                self.counters.echoes_said += 1;
                self.desk
                    .marker
                    .mark_number(StageEcho::OrderTOSpeech.number(), cause);
                self.journal.note(cause, self.desk.phrase.as_str());
                self.awaited.note_order(Instant::now());
                self.note_letter_said();
                // what the key brings, such as a proposal, goes after its echo
                if let Some(arrival_ns) = self.desk.causes.arrival_of(cause) {
                    self.announcement.answered_ns = arrival_ns;
                }
            }
            Err(SpeechRefusal::NoRoom) => {
                if !follows {
                    self.writing.notice.disarm();
                }
                self.counters.rejections_queue += u32::from(!follows);
                self.refuse_letter();
            }
            Err(SpeechRefusal::Unsayable) => {
                self.writing.notice.disarm();
                self.counters.declined_items += 1;
            }
            Err(error) => {
                self.writing.notice.disarm();
                return Err(error.into());
            }
        }
        Ok(())
    }

    /// the focus changed: the characters waiting for confirmation belonged to the previous field
    /// and will not be said when the inserted text of the new field arrives.
    pub(super) fn discard_echo_pending(&mut self) {
        self.cancel_echo_of_fragment();
        self.cancel_letter_typed_over();
        self.writing.confirmed.discard_item();
    }

    /// The focus is another one: what waited for the field before goes away.
    pub(super) fn move_echo_to_new_focus(&mut self) {
        self.cancel_echo_of_fragment();
        self.cancel_letter_typed_over();
        self.writing.confirmed.move_to_new_focus();
    }

    /// Keeps the focused object's text events to match them against the keyboard.
    pub(super) fn save_echo_of_the_batch(&mut self) {
        if self.writing.mode == EchoMode::No {
            return;
        }
        self.save_echo_inserted();
        if self.writing.mode != EchoMode::Immediate {
            self.note_typed_over();
        }
        self.save_edition_of_the_batch();
    }

    /// Keeps the insertions of the focused field until they are matched with the keys.
    pub(super) fn save_echo_inserted(&mut self) {
        if matches!(self.writing.mode, EchoMode::No | EchoMode::Immediate) {
            return;
        }
        let bus = self.desk.bus.as_str();
        let path = self.desk.path.as_str();
        let mirror = self.desk.live.service_ref().mirror();
        let focus = ReferenceObject { sender: bus, path };
        let mut changes = self.events.told().filter(|(event, _)| {
            matches!(event.what, Happening::Text { .. }) && event_in_focus(mirror, focus, event)
        });
        let Some(first_element) = changes.next() else {
            return;
        };
        if !self.field_of_echo().keeps_insertion() {
            return;
        }
        let writers = &mut self.cursor_text.inner;
        for (event, hour) in std::iter::once(first_element).chain(changes) {
            if let Some(author) = writers.author(mirror, focus, event.source) {
                let times = (hour, self.desk.marker.nanos_of(hour));
                self.writing
                    .confirmed
                    .letters
                    .save_change(change_of(&event), author, times);
            }
        }
    }
}
