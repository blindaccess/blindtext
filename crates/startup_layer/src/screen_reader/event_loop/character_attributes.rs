use std::error::Error;
use std::fmt::Write as _;
use std::time::Instant;

use domain::{CharacterFormat, ClassAnnouncement, ObjectId, RangeText};
use infrastructure_atspi::input_event::ReferenceObject;
use infrastructure_atspi::service::{
    RequestAttributesCharacter, SegmentFormat, StateAttributesCharacter,
};
use infrastructure_speech::ErrorEngineSpeech;
use messages::character_attributes::{unavailable, write_character_format};

use super::{ReaderLoop, reverberation::focus_allows_reading};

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
    pub(super) fn new_item() -> Self {
        Self {
            announce_changes: false,
            pending: None,
            request: RequestAttributesCharacter::new_item(),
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
                (range_extent.startup_state()..range_extent.end_point()).contains(&item_position)
            })
    }
}

impl ReaderLoop {
    pub(super) fn request_attributes_character(&mut self) -> Result<(), Box<dyn Error>> {
        let cause = self.origin_state.of_source(self.indicator.now_ns());
        self.ask_format(cause, false)
    }

    // Ask for the format at the cursor, because the user wants to hear it.
    fn ask_format(&mut self, cause: u32, is_retry: bool) -> Result<(), Box<dyn Error>> {
        let Some(navigation_target) = self.focus_for_attributes_character() else {
            return self.say_format_no_available(cause);
        };
        let accessible_object = ReferenceObject {
            sender: self.bus.as_str(),
            file_path: self.file_path.as_str(),
        };
        let attributes = &mut self.commands.character_attributes;
        if self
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

    pub(super) fn request_format_to_the_navigate(&mut self, item_position: i32, cause: u32) {
        // it is queried even when the format announcement is off: the spelling tone needs it.
        if self
            .commands
            .character_attributes
            .knows_position(item_position)
        {
            return;
        }
        let Some(navigation_target) = self.focus_for_attributes_character() else {
            return;
        };
        let accessible_object = ReferenceObject {
            sender: self.bus.as_str(),
            file_path: self.file_path.as_str(),
        };
        let attributes = &mut self.commands.character_attributes;
        let startup_state = self.live.service().start_segment_attributes(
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

    pub(super) fn advance_attributes_character(&mut self) -> Result<(), Box<dyn Error>> {
        let Some(search_query) = self.commands.character_attributes.pending else {
            return Ok(());
        };
        if self.focus_for_attributes_character() != Some(search_query.navigation_target) {
            self.cancel_attributes_character();
            return Ok(());
        }
        let accessible_object = ReferenceObject {
            sender: self.bus.as_str(),
            file_path: self.file_path.as_str(),
        };
        let attributes = &mut self.commands.character_attributes;
        let outcome = self
            .live
            .service()
            .advance_attributes_character(&mut attributes.request, accessible_object);
        let range_segment = match outcome {
            Ok(StateAttributesCharacter::InProgress) => return Ok(()),
            Ok(StateAttributesCharacter::Format) => attributes.request.take_segment(),
            Ok(StateAttributesCharacter::Unsuccessful) | Err(_) => None,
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
    ) -> Result<(), Box<dyn Error>> {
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
        self.phrase.clear();
        let previous = match search_query.usage_text {
            Use::CommandLine => None,
            Use::Navigation => previous,
        };
        write_character_format(
            &mut self.phrase,
            &range_segment.value_format,
            previous,
            self.voice.language(),
        )?;
        attributes.register_entry(range_segment);
        match search_query.usage_text {
            Use::CommandLine => self.say_response_command(search_query.cause),
            Use::Navigation => {
                self.sound_spelling(enters_misspelling);
                if self.phrase.is_empty() {
                    return Ok(());
                }
                self.say_change_of_format(search_query.cause)
            }
        }
    }

    // the tone sounds on entering a marked span, at the end of the current phrase (f19.010)
    fn sound_spelling(&mut self, enters_misspelling: bool) {
        if enters_misspelling {
            self.voice.arm_spelling_tone();
        }
    }

    fn say_change_of_format(&mut self, cause: u32) -> Result<(), Box<dyn Error>> {
        self.voice.assign_cause(cause);
        match super::super::speech_output::announce(
            &mut self.voice,
            self.phrase.as_str(),
            ClassAnnouncement::ContinuationFocus,
        ) {
            Ok(()) => {
                self.journal.note(cause, self.phrase.as_str());
                self.last_order = Instant::now();
            }
            Err(ErrorEngineSpeech::QueueFull) => self.counters.rejections_queue += 1,
            Err(ErrorEngineSpeech::TextLong | ErrorEngineSpeech::TextWithNul) => {
                self.counters.declined_items += 1;
            }
            Err(error) => return Err(error.into()),
        }
        Ok(())
    }

    pub(super) fn cancel_attributes_character(&mut self) {
        let attributes = &mut self.commands.character_attributes;
        if attributes.pending.take().is_some() {
            self.live
                .service()
                .cancel_attributes_character(&mut attributes.request);
        }
    }

    pub(super) fn olvidar_attributes_character(&mut self) {
        self.cancel_attributes_character();
        self.commands.character_attributes.range_extent = None;
        self.commands.character_attributes.last_entry = None;
    }

    pub(super) fn invalidate_format_of_the_batch(&mut self) -> Result<(), Box<dyn Error>> {
        let change_event =
            self.verification_batch
                .displayable_with_time()
                .any(|(input_event, _, _)| {
                    input_event.class_kind == "Object"
                        && matches!(
                            input_event.value_type,
                            "TextChanged" | "TextAttributesChanged"
                        )
                        && input_event.accessible_object.sender == self.bus.as_str()
                        && input_event.accessible_object.file_path == self.file_path.as_str()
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
        focus_allows_reading(
            self.live.service_ref(),
            self.bus.as_str(),
            self.file_path.as_str(),
        )
        .then_some(navigation_target)
    }

    fn say_format_no_available(&mut self, cause: u32) -> Result<(), Box<dyn Error>> {
        self.phrase.clear();
        self.phrase.write_str(unavailable(self.voice.language()))?;
        self.say_response_command(cause)
    }
}
