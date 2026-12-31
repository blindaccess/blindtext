use crate::LoopError;
use std::fmt::Write as _;

use crate::applications::RequestAttributesCharacter;
use application_layer::{
    known_objects::text_field::allows_reading,
    queries::{AskedFormat, EventBatch, FormatQueries, Reply, SegmentFormat},
    voice_port::Tone,
    waiting_speech::Scope,
};
use domain::{CharacterFormat, ClassAnnouncement, Happening, ObjectId, RangeText, ReferenceObject};
use messages::character_attributes::{unavailable, write_character_format};

use super::ReaderLoop;

#[derive(Clone, Copy)]
struct Query {
    navigation_target: ObjectId,
    cause: u32,
    usage_text: Use,
    /// The format changed while it was asked, so this is the second question.
    is_retry: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Use {
    CommandLine,
    Navigation,
}

pub(super) struct AttributesCharacter {
    pub(super) announce_changes: bool,
    pending: Option<Query>,
    request: RequestAttributesCharacter,
    last_entry: Option<CharacterFormat>,
    range_extent: Option<RangeText>,
}

impl AttributesCharacter {
    pub(super) fn new() -> Self {
        Self {
            announce_changes: false,
            pending: None,
            request: RequestAttributesCharacter::default(),
            last_entry: None,
            range_extent: None,
        }
    }

    fn register_entry(&mut self, range_segment: SegmentFormat) {
        self.range_extent = Some(range_segment.range_extent);
        self.last_entry = Some(range_segment.value_format);
    }

    fn knows_position(&self, item_position: i32) -> bool {
        self.range_extent
            .zip(usize::try_from(item_position).ok())
            .is_some_and(|(range_extent, item_position)| {
                (range_extent.start()..range_extent.end()).contains(&item_position)
            })
    }
}

impl ReaderLoop {
    pub(super) fn request_attributes_character(&mut self) -> Result<(), LoopError> {
        let cause = self.desk.causes.of_source(self.desk.marker.now_ns());
        self.ask_format(cause, false)
    }

    // Ask for the format at the cursor, because the user wants to hear it.
    fn ask_format(&mut self, cause: u32, is_retry: bool) -> Result<(), LoopError> {
        let Some(navigation_target) = self.focus_for_attributes_character() else {
            return self.say_format_no_available(cause);
        };
        let accessible_object = ReferenceObject {
            sender: self.desk.bus.as_str(),
            path: self.desk.path.as_str(),
        };
        let attributes = &mut self.commands.character_attributes;
        if self
            .desk
            .live
            .service()
            .start_attributes_character(&mut attributes.request, accessible_object)
            .is_err()
        {
            return self.say_format_no_available(cause);
        }
        attributes.pending = Some(Query {
            navigation_target,
            cause,
            usage_text: Use::CommandLine,
            is_retry,
        });
        Ok(())
    }

    // The cursor came back to a known place, so the format of the one that it left is not told.
    fn leave_format_of_another_place(&mut self) {
        let pending = self.commands.character_attributes.pending;
        if pending.is_some_and(|query| query.usage_text == Use::Navigation) {
            self.cancel_attributes_character();
        }
    }

    pub(super) fn request_format_to_the_navigate(&mut self, item_position: i32, cause: u32) {
        // it is queried even when the format announcement is off: the spelling tone needs it.
        if self
            .commands
            .character_attributes
            .knows_position(item_position)
        {
            self.leave_format_of_another_place();
            return;
        }
        let Some(navigation_target) = self.focus_for_attributes_character() else {
            return;
        };
        let accessible_object = ReferenceObject {
            sender: self.desk.bus.as_str(),
            path: self.desk.path.as_str(),
        };
        let attributes = &mut self.commands.character_attributes;
        let startup_state = self.desk.live.service().start_segment_attributes(
            &mut attributes.request,
            accessible_object,
            item_position,
        );
        if startup_state.is_ok() {
            attributes.pending = Some(Query {
                navigation_target,
                cause,
                usage_text: Use::Navigation,
                is_retry: false,
            });
        }
    }

    pub(super) fn advance_attributes_character(&mut self) -> Result<(), LoopError> {
        let Some(search_query) = self.commands.character_attributes.pending else {
            return Ok(());
        };
        if self.focus_for_attributes_character() != Some(search_query.navigation_target) {
            self.cancel_attributes_character();
            // the user is still there, but the text cannot be read any more
            let is_same = self.focus_current() == Some(search_query.navigation_target);
            return if is_same && search_query.usage_text == Use::CommandLine {
                self.say_format_no_available(search_query.cause)
            } else {
                Ok(())
            };
        }
        let accessible_object = ReferenceObject {
            sender: self.desk.bus.as_str(),
            path: self.desk.path.as_str(),
        };
        let attributes = &mut self.commands.character_attributes;
        let outcome = self
            .desk
            .live
            .service()
            .advance_attributes_character(&mut attributes.request, accessible_object);
        let range_segment = match outcome {
            Ok(Reply::Pending) => return Ok(()),
            Ok(Reply::Ready(())) => attributes.request.take_segment(),
            Ok(Reply::Unavailable) | Err(_) => None,
        };
        if let Some(range_segment) = range_segment {
            return self.receive_format(search_query, range_segment);
        }
        self.cancel_attributes_character();
        if search_query.usage_text == Use::CommandLine {
            return self.say_format_no_available(search_query.cause);
        }
        Ok(())
    }

    fn receive_format(
        &mut self,
        search_query: Query,
        range_segment: SegmentFormat,
    ) -> Result<(), LoopError> {
        let attributes = &mut self.commands.character_attributes;
        attributes.pending = None;
        let previous = attributes.last_entry.as_ref();
        let enters_misspelling = search_query.usage_text == Use::Navigation
            && range_segment.value_format.is_misspelled()
            && !previous.is_some_and(CharacterFormat::is_misspelled);
        if search_query.usage_text == Use::Navigation
            && (!attributes.announce_changes
                || previous.is_none_or(|previous| *previous == range_segment.value_format))
        {
            attributes.register_entry(range_segment);
            self.sound_spelling(enters_misspelling);
            return Ok(());
        }
        self.desk.phrase.clear();
        let previous = match search_query.usage_text {
            Use::CommandLine => None,
            Use::Navigation => previous,
        };
        write_character_format(
            &mut self.desk.phrase,
            &range_segment.value_format,
            previous,
            self.desk.language,
        )?;
        attributes.register_entry(range_segment);
        match search_query.usage_text {
            Use::CommandLine => self.say_response_command(search_query.cause),
            Use::Navigation => {
                self.sound_spelling(enters_misspelling);
                if self.desk.phrase.is_empty() {
                    return Ok(());
                }
                self.say_change_of_format(search_query.navigation_target)
            }
        }
    }

    // the tone sounds on entering a marked span, at the end of the current phrase (f19.010)
    fn sound_spelling(&mut self, enters_misspelling: bool) {
        if enters_misspelling {
            self.voice.play(Tone::Spelling);
        }
    }

    // Say a change after what sounds. Without room it waits, while the focus is the same.
    fn say_change_of_format(&mut self, object: ObjectId) -> Result<(), LoopError> {
        let phrase = self.desk.phrase;
        let scope = Scope::Object(object);
        self.speak_in(scope, phrase.as_str(), ClassAnnouncement::ContinuationFocus)
            .map(|_| ())
    }

    pub(super) fn cancel_attributes_character(&mut self) {
        let attributes = &mut self.commands.character_attributes;
        if attributes.pending.take().is_some() {
            self.desk
                .live
                .service()
                .cancel_attributes_character(&mut attributes.request);
        }
    }

    pub(super) fn forget_attributes_character(&mut self) {
        self.cancel_attributes_character();
        self.commands.character_attributes.range_extent = None;
        self.commands.character_attributes.last_entry = None;
    }

    pub(super) fn invalidate_format_of_the_batch(&mut self) -> Result<(), LoopError> {
        let focus = ReferenceObject {
            sender: self.desk.bus.as_str(),
            path: self.desk.path.as_str(),
        };
        let change_event = self.events.told().any(|(event, _)| {
            matches!(event.what, Happening::Text { .. } | Happening::TextFormat)
                && event.source == focus
        });
        if !change_event {
            return Ok(());
        }
        let asked = self.commands.character_attributes.pending;
        self.cancel_attributes_character();
        self.commands.character_attributes.range_extent = None;
        // Who asked for the format still waits for an answer.
        match asked.filter(|query| query.usage_text == Use::CommandLine) {
            Some(query) if query.is_retry => self.say_format_no_available(query.cause),
            Some(query) => self.ask_format(query.cause, true),
            None => Ok(()),
        }
    }

    fn focus_for_attributes_character(&self) -> Option<ObjectId> {
        let navigation_target = self.focus_current()?;
        allows_reading(
            self.desk.live.service_ref().mirror(),
            self.desk.bus.as_str(),
            self.desk.path.as_str(),
        )
        .then_some(navigation_target)
    }

    fn say_format_no_available(&mut self, cause: u32) -> Result<(), LoopError> {
        self.desk.phrase.clear();
        self.desk
            .phrase
            .write_str(unavailable(self.desk.language))?;
        self.say_response_command(cause)
    }
}
