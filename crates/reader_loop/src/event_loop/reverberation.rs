//! character echo: speaking what the user types in an editable field.
//!
//! two modes. In `immediate` the character goes out as soon as the input thread delivers the key;
//! in `confirmed` it goes out when the `object:text-changed:insert` event of the focused object
//! arrives. the two paths are exclusive, so a character is not said twice. there is never echo in a
//! password field. the character travels in a fixed buffer and the waiting queue is a preallocated
//! array: the path does not reserve memory.

use crate::LoopError;
use std::time::Instant;

use accessible_mirror::{
    Mirror,
    interfaces::{Interface, Interfaces},
    navigation_target::in_password,
    option_flags,
};
use application_layer::{
    SpeechRefusal, keyboard_port::ReceivedKey, marks::StageEcho, queries::EventBatch,
    typed_letters::ConfirmedLetter,
};
use domain::{
    AccessibleObject, EchoMode, Happening, ObjectAddress, ObjectId, ReferenceObject, Role, State,
    object_current,
};
use messages::write_character_in;

use super::ReaderLoop;
use super::batch::object_of_mirror;
use super::confirmed_echo::{Field, change_of};
use super::text_cursor::{MASK_CONTROL, event_in_focus};

// Require a known public role before using provider text.
pub(super) fn allows_provider_text(mirror: &Mirror, source: ReferenceObject<'_>) -> bool {
    mirror
        .id_of(source.sender, source.file_path)
        .and_then(|id| mirror.accessible_object(id))
        .is_some_and(|view| {
            object_current(view.states)
                && !view.obsolete(option_flags::OBSOLETE_ROLE)
                && !view.role.is_private()
                && !in_password(mirror, view.id)
        })
}

// Tell whether an object that was public may be secret now. One that is gone cannot change any more.
pub(super) fn may_be_secret(mirror: &Mirror, object: ObjectId) -> bool {
    mirror.accessible_object(object).is_some_and(|view| {
        view.obsolete(option_flags::OBSOLETE_ROLE)
            || view.role.is_private()
            || in_password(mirror, object)
    })
}

// Tell whether the mirror has the card of an object.
fn is_known_object(mirror: &Mirror, source: ReferenceObject<'_>) -> bool {
    mirror
        .id_of(source.sender, source.file_path)
        .is_some_and(|id| mirror.accessible_object(id).is_some())
}

/// «Decir todo» also supports read-only selectable text.
pub(super) fn focus_allows_reading(
    service: &crate::applications::Service,
    bus: &str,
    file_path: &str,
) -> bool {
    let Some(accessible_object) = object_of_mirror(service, bus, file_path) else {
        return false;
    };
    if in_password(service.mirror(), accessible_object.id) {
        return false;
    }
    if allows_echo(accessible_object) {
        return true;
    }
    service
        .mirror()
        .accessible_object(accessible_object.id)
        .is_some_and(|view| {
            !view.obsolete(option_flags::OBSOLETE_STATES | option_flags::OBSOLETE_INTERFACES)
                && allows_reading_selectable(accessible_object, view.interfaces)
        })
}

fn allows_reading_selectable(
    accessible_object: AccessibleObject<'_>,
    interfaces: Interfaces,
) -> bool {
    !accessible_object.role.is_private()
        && accessible_object.states.includes(State::TextSelectable)
        && interfaces.has(Interface::Text)
}

/// the character spoken in a key's echo: the one it has that is not a control character. arrows,
/// Tab, Escape, Home, End, F1 to F12 and the modifiers produce none, so they do not echo. Enter
/// only counts for word and sentence echo, because it ends the last one.
fn character_of_echo(character: Option<char>, current_status: u32, mode: EchoMode) -> Option<char> {
    let character = character.filter(|_| current_status & MASK_CONTROL == 0)?;
    match character {
        '\r' | '\n' if matches!(mode, EchoMode::Word | EchoMode::Sentence) => Some('\n'),
        character => (!character.is_control()).then_some(character),
    }
}

/// Whether what is typed here can be said: any editable object with a known role, also the body
/// of a mail or an address bar, but never a password. A terminal says its own output.
pub(super) fn allows_echo(accessible_object: AccessibleObject<'_>) -> bool {
    !accessible_object.role.is_private()
        && accessible_object.role != Role::Terminal
        && accessible_object.states.includes(State::Editable)
}

impl ReaderLoop {
    // Tell whether an object that wrote something may be secret by now.
    pub(super) fn may_hide(&self, source: &ObjectAddress) -> bool {
        let mirror = self.live.service_ref().mirror();
        let source = source.as_reference();
        mirror
            .id_of(source.sender, source.file_path)
            .is_some_and(|object| may_be_secret(mirror, object))
    }

    // Tell whether the text that "say all" reads now can be said.
    pub(super) fn reading_source_allowed(&self) -> bool {
        self.commands.say_all.as_ref().is_some_and(|reading| {
            let source = reading.course.object().as_reference();
            allows_provider_text(self.live.service_ref().mirror(), source)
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
        let key = self.origin_state.last_key();
        let cause = if field == Field::Open {
            self.origin_state.claim_last()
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
        let currently = self
            .verification_batch
            .backlog_clock()
            .unwrap_or_else(Instant::now);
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
        let mirror = self.live.service_ref().mirror();
        let source = reverberation.source.as_reference();
        if is_known_object(mirror, source) && !allows_provider_text(mirror, source) {
            return Ok(());
        }
        let hour = self.indicator.nanos_of(reverberation.hour);
        self.indicator
            .mark_number_in(StageEcho::TextInserted.number(), reverberation.cause, hour);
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
        self.phrase.clear();
        // the fixed buffer never returns an error
        let _ = write_character_in(&mut self.phrase, character, self.language);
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
            self.voice.keep_going(self.phrase.as_str())
        } else {
            self.voice.say_echo(self.phrase.as_str(), character)
        };
        match ordered {
            Ok(()) => {
                self.counters.echoes_said += 1;
                self.indicator
                    .mark_number(StageEcho::OrderTOSpeech.number(), cause);
                self.journal.note(cause, self.phrase.as_str());
                self.awaited.note_order(Instant::now());
                self.note_letter_said();
                // what the key brings, such as a proposal, goes after its echo
                if let Some(arrival_ns) = self.origin_state.arrival_of(cause) {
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
        let bus = self.bus.as_str();
        let file_path = self.file_path.as_str();
        let mirror = self.live.service_ref().mirror();
        let focus = ReferenceObject {
            sender: bus,
            file_path,
        };
        let mut changes = self.verification_batch.told().filter(|(event, _)| {
            matches!(event.what, Happening::Text { .. }) && event_in_focus(mirror, focus, event)
        });
        let Some(first_element) = changes.next() else {
            return;
        };
        if !self.field_of_echo().keeps_insertion() {
            return;
        }
        let writers = &mut self.spoken_text.inner;
        for (event, hour) in std::iter::once(first_element).chain(changes) {
            if let Some(author) = writers.author(mirror, focus, event.source) {
                let times = (hour, self.indicator.nanos_of(hour));
                self.writing
                    .confirmed
                    .letters
                    .save_change(change_of(&event), author, times);
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use domain::{AccessibleObject, Attributes, EchoMode, ObjectId, Role, State, StateSet};

    use super::super::test_events::{declare_old, mirror_with};
    use super::{Field, ReferenceObject, allows_provider_text, may_be_secret};
    use super::{Interface, Interfaces, allows_reading_selectable};
    use super::{MASK_CONTROL, allows_echo, character_of_echo};

    #[test]
    fn nonwriting_keys_do_not_echo_characters() {
        // arrows, Tab, Escape, End and Home carry no character; F1 neither
        let echo = |character| character_of_echo(character, 0, EchoMode::ConfirmedItem);
        assert_eq!(echo(None), None);
        // Enter in a single-line field
        assert_eq!(echo(Some('\r')), None);
        assert_eq!(echo(Some('\u{1b}')), None);
        assert_eq!(echo(Some('\u{7f}')), None);
        assert_eq!(echo(Some('a')), Some('a'));
        assert_eq!(echo(Some(' ')), Some(' '));
        assert_eq!(echo(Some('ñ')), Some('ñ'));
    }

    #[test]
    fn single_letter_control_is_not_queued_as_typed_text() {
        let echo = |character, state| character_of_echo(Some(character), state, EchoMode::Word);
        assert_eq!(echo('l', MASK_CONTROL), None);
        assert_eq!(echo('x', 0), Some('x'));
        assert_eq!(echo('X', 1), Some('X'));
    }

    // Enter ends the last word of a line, but an Escape writes nothing.
    #[test]
    fn enter_ends_a_word_and_a_sentence() {
        for mode in [EchoMode::Word, EchoMode::Sentence] {
            assert_eq!(character_of_echo(Some('\r'), 0, mode), Some('\n'));
            assert_eq!(character_of_echo(Some('\u{1b}'), 0, mode), None);
        }
    }

    fn accessible_object(role: Role, states: &[State]) -> AccessibleObject<'static> {
        let mut item_set = StateSet::default();
        for current_status in states {
            item_set.insert_item(*current_status);
        }
        AccessibleObject {
            id: ObjectId::new(1).unwrap(),
            role,
            states: item_set,
            object_name: None,
            details: None,
            parent_node: None,
            amount_children: Some(0),
            size_of_group: None,
            index_in_parent: None,
            attributes: Attributes::default(),
        }
    }

    #[test]
    fn selectable_text_can_be_read_without_enabling_echo() {
        let mut interfaces = Interfaces::default();
        interfaces.add(Interface::Text);
        let selection = [State::TextSelectable];
        let accessible_label = accessible_object(Role::Caption, &selection);
        assert!(allows_reading_selectable(accessible_label, interfaces));
        assert!(!allows_echo(accessible_label));
        assert!(!allows_reading_selectable(
            accessible_label,
            Interfaces::default()
        ));
        assert!(!allows_reading_selectable(
            accessible_object(Role::Caption, &[]),
            interfaces
        ));
        assert!(!allows_reading_selectable(
            accessible_object(Role::FieldOfPassword, &selection),
            interfaces,
        ));
    }

    // A label that becomes something else may become a password, so its text is not taken.
    #[test]
    fn the_text_of_an_object_that_changes_is_not_taken() {
        let source = ReferenceObject {
            sender: ":1.7",
            file_path: "/label",
        };
        let mut mirror = mirror_with(source.sender, source.file_path, "", Role::Caption);
        assert!(allows_provider_text(&mirror, source));
        declare_old(
            &mut mirror,
            source.sender,
            source.file_path,
            "accessible-role",
        );
        assert!(!allows_provider_text(&mirror, source));
    }

    // What is typed in a text inside a password, or announced from there, is as secret as the password.
    #[test]
    fn an_object_inside_a_password_is_secret() {
        let source = ReferenceObject {
            sender: ":1.7",
            file_path: "/field/text",
        };
        for (parent, is_secret) in [(Role::FieldOfPassword, true), (Role::FieldOfText, false)] {
            let mut mirror = mirror_with(source.sender, "/field", "", parent);
            let mut states = StateSet::default();
            states.insert_item(State::Editable);
            let mut text = mirror.edit(source.sender, source.file_path).unwrap();
            text.index_card("", "", 0, Some((source.sender, "/field")));
            text.role(Role::TextContent.input_value());
            text.states(states);
            text.interfaces(Interfaces::default());
            let id = mirror.id_of(source.sender, source.file_path).unwrap();
            assert_eq!(allows_provider_text(&mirror, source), !is_secret);
            assert_eq!(may_be_secret(&mirror, id), is_secret);
            let field = Field::of_view(&mirror, mirror.accessible_object(id).as_ref());
            let expected = if is_secret {
                Field::Password
            } else {
                Field::Open
            };
            assert_eq!(field, expected);
        }
    }

    #[test]
    fn password_field_never_echoes() {
        assert!(!allows_echo(accessible_object(
            Role::FieldOfPassword,
            &[State::Editable]
        )));
    }

    #[test]
    fn any_editable_object_echoes_what_is_typed() {
        for role in [
            Role::TextContent,
            Role::FieldOfText,
            Role::DocumentOfText,
            Role::DocumentWeb,
            Role::FrameCombined,
        ] {
            assert!(
                allows_echo(accessible_object(role, &[State::Editable])),
                "{role:?}"
            );
        }
        assert!(!allows_echo(accessible_object(Role::FieldOfText, &[])));
        for role in [Role::Terminal, Role::Unknown, Role::Invalid] {
            assert!(!allows_echo(accessible_object(role, &[State::Editable])));
        }
    }

    #[test]
    fn paragraph_echo_is_allowed_only_when_editable() {
        assert!(allows_echo(accessible_object(
            Role::Paragraph,
            &[State::Editable]
        )));
        assert!(!allows_echo(accessible_object(Role::Paragraph, &[])));
    }
}
