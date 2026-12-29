//! the reader's commands that come through its shortcuts (f11.015 to f11.017).
//!
//! - say all from the position: in an object with text it requests the lines from the cursor
//!   through the same asynchronous cursor request, queues them and waits for one to start sounding
//!   before requesting the next, so there is never more than one line ahead of the one sounding.
//! - where am I: assembles the full focus from the mirror (ancestors, name, role, states with their
//!   absences, position and description) and says it all at once.
//! - exit: says «Lector cerrado.», waits for it to sound, and lets the run finish the normal way,
//!   which releases the captures and unregisters the events.

use std::error::Error;
use std::fmt::Write as _;
use std::time::Instant;

use domain::{CAPACITY_SEGMENTS, ReaderCommand, SegmentsPresentation, TextFixed, TraversalStream};
use infrastructure_atspi::service::{RequestStream, TextGranularity};
use messages::command_notice::CommandNotice;
use messages::speak_focus::{
    CAPACITY_PHRASE_FOCUS, FocusParts, write_focus, write_focus_continuation,
};

use super::super::speech_output::OrderOfReading;
use super::ReaderLoop;
use super::batch::object_of_mirror;
use super::relations::Destination;
use super::spoken_text::{AncestorPresentation, write_ancestors};

mod action_list;
mod default_button;
mod exit_reader;
mod link_destination;
mod object_navigation;
mod say_all_skip;
mod say_all_text;
mod selection_current;
mod size_position;
mod speech_pause;
mod status_bar;
mod system_info;
pub(super) mod voice_choice;
mod where_detailed;
mod window_title;

pub(super) use say_all_text::write_part;

/// the state of the commands that lives in the loop.
pub(super) struct CommandState {
    pub character_attributes: super::character_attributes::AttributesCharacter,
    pub audit: Option<super::audit::ReviewFlat>,
    pub(super) sleeping_apps: super::application_sleep::SleepingApps,
    pub(super) web_positions: super::audit::WebPositions,
    pub(super) web_navigation: super::audit::WebNavigation,
    pub(super) structure: super::audit::StructuralNavigation,
    navigation: object_navigation::NavigationState,
    /// what remains of say-all from the position, if it is running (f11.015).
    pub say_all: Option<SayAll>,
    pub(super) web_say_all: Option<super::continuous_reading::WebSayAll>,
    pub(super) say_all_on_page_load: bool,
    /// say-all cut by a key, in case it needs to skip forward or back (f20.010).
    pub paused: Option<say_all_skip::PausedSayAll>,
    pub query_stream: RequestStream,
    /// What Control silenced, until it goes on or is forgotten.
    pub held: Option<speech_pause::HeldSpeech>,
    pub(super) stream_lookup: Option<Box<super::continuous_reading::StreamLookup>>,
    pub window_title: window_title::TitleRequest,
    pub link: link_destination::LinkRequest,
    pub selection: selection_current::SelectionRequest,
    pub extents: size_position::ExtentsRequest,
    pub actions: action_list::ActionsRequest,
    /// when «where am I» was last pressed, to recognize a double press.
    pub last_where_i_am: Option<Instant>,
    /// when the time was last requested: the second press says the date (f20.029).
    pub last_time: Option<Instant>,
    pub stream_pending: bool,
    pub first_part: FirstPart,
    pub candidate_reverse: Option<Destination>,
    pub loading: super::document_load::MemoryLoad,
    /// the focus data for «where am I», in a separate buffer (f11.016).
    pub continuation: TextFixed<CAPACITY_PHRASE_FOCUS>,
    /// cause of the command announcements, for the journal.
    pub cause: u32,
    /// closing the reader with its shortcut was requested (f11.017).
    pub exit_request: Option<Instant>,
    /// Caps Lock and Num Lock, to say when they change.
    pub lock_keys: super::lock_keys::LockKeys,
    /// The voice that speaks and the one that the key goes over.
    pub voice: voice_choice::VoiceChoice,
    /// resolves the shortcuts for each key; if they could not be assembled, there are no shortcuts.
    pub shortcuts: Option<infrastructure_wayland::ProcessorShortcuts<'static>>,
}

impl CommandState {
    /// empty state, with its buffer already reserved.
    pub(super) fn new_item() -> Self {
        Self {
            character_attributes: super::character_attributes::AttributesCharacter::new_item(),
            audit: None,
            sleeping_apps: super::application_sleep::SleepingApps::default(),
            web_positions: super::audit::WebPositions::default(),
            web_navigation: super::audit::WebNavigation::default(),
            structure: super::audit::StructuralNavigation::default(),
            navigation: object_navigation::NavigationState::default(),
            say_all: None,
            web_say_all: None,
            say_all_on_page_load: false,
            paused: None,
            held: None,
            query_stream: RequestStream::new_item(),
            stream_lookup: None,
            window_title: window_title::TitleRequest::new_item(),
            link: link_destination::LinkRequest::new_item(),
            selection: selection_current::SelectionRequest::new_item(),
            extents: size_position::ExtentsRequest::new_item(),
            actions: action_list::ActionsRequest::new_item(),
            last_where_i_am: None,
            last_time: None,
            stream_pending: false,
            first_part: FirstPart::NotAwaited,
            candidate_reverse: None,
            loading: super::document_load::MemoryLoad::default(),
            continuation: TextFixed::new_item(),
            cause: 0,
            exit_request: None,
            lock_keys: super::lock_keys::LockKeys::default(),
            voice: voice_choice::VoiceChoice::default(),
            shortcuts: super::shortcuts::processor_for(domain::ReaderKey::Insert).ok(),
        }
    }
}

/// A reading that starts where the application has its cursor, before the reader knows the place.
pub(super) const AT_CURSOR: i32 = -1;

/// Objects that a continuous reading remembers, to notice that it goes around in circles.
const RECENT_OBJECTS: usize = 16;

/// Whether the user has asked to say all and nothing of it has been said yet.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum FirstPart {
    Awaited,
    NotAwaited,
    /// Something was said, and then the application stopped answering.
    Broken,
}

/// what remains of say-all: where the next line starts and whether it waits for the previous one to
/// sound.
pub(super) struct SayAll {
    pub traversal: TraversalStream<Destination, RECENT_OBJECTS>,
    pub following: i32,
    pub waiting_order: Option<OrderOfReading>,
    /// The text that the voice had no room for.
    pub refused: Option<say_all_text::RefusedText>,
    /// reads by sentence; returns to lines where the application does not provide sentences
    /// (f20.008).
    pub granularity: TextGranularity,
    /// The parts that sounded, to go back from the last one (f20.010).
    pub sounded: say_all_skip::SoundedParts,
    /// The end of a sentence that does not fit in a phrase and is being read by parts.
    pub rest: Option<i32>,
    /// The same end when the last text was asked, to ask it again after a pause.
    pub asked_rest: Option<i32>,
    /// The rest of a sentence failed once and was asked again.
    pub asked_again: bool,
    /// The voice could not say the last part, and it was given again.
    pub said_again: bool,
    /// The end of the last sentence that was said by parts, to go back inside it.
    pub sentence_end: Option<i32>,
}

impl ReaderLoop {
    /// executes the command that resolved a reader shortcut.
    pub(super) fn execute_command(
        &mut self,
        reader_command: ReaderCommand,
    ) -> Result<(), Box<dyn Error>> {
        self.forget_other_presses(reader_command);
        if let Some(result) = self.execute_table_navigation(reader_command) {
            return result;
        }
        if let Some(direction) = object_navigation::ObjectMove::from_command(reader_command) {
            return self.navigate_object(direction);
        }
        if let Some(result) = self.execute_review_command(reader_command) {
            return result;
        }
        self.execute_shortcut(reader_command)
    }

    // Only two presses in a row of the same command are a double one.
    fn forget_other_presses(&mut self, command: ReaderCommand) {
        if !matches!(command, ReaderCommand::SayTheTime) {
            self.commands.last_time = None;
        }
        if !matches!(command, ReaderCommand::WhereIAmBasic) {
            self.commands.last_where_i_am = None;
        }
    }

    // Dispatch shortcuts after the table, object and review handlers.
    fn execute_shortcut(&mut self, reader_command: ReaderCommand) -> Result<(), Box<dyn Error>> {
        match reader_command {
            ReaderCommand::ToggleModeNavigationANDModeFocus => self.toggle_web_navigation(),
            ReaderCommand::SayAllFromThePosition => self.start_say_all(),
            ReaderCommand::WhereIAmBasic => self.say_where_i_am_pressed(),
            ReaderCommand::ReadAttributesOfCharacter => self.request_attributes_character(),
            ReaderCommand::ExitOfReader => self.close_per_shortcut(),
            ReaderCommand::ChangeOfVoice => self.choose_next_voice(),
            ReaderCommand::Activate => self.activate_navigated_object(),
            _ => self.execute_window_command(reader_command),
        }
    }

    /// says everything from the cursor if the focus has text; otherwise it says the full focus.
    fn start_say_all(&mut self) -> Result<(), Box<dyn Error>> {
        if !super::reverberation::focus_allows_reading(
            self.live.service_ref(),
            self.bus.as_str(),
            self.file_path.as_str(),
        ) {
            return self.say_where_i_am();
        }
        let Some(destination) = Destination::desde(self.text_source()) else {
            return self.say_command_notice(CommandNotice::Unavailable);
        };
        let cursor = self.spoken_text.cursor;
        let granularity = if self.programming_text() {
            TextGranularity::Line
        } else {
            TextGranularity::Sentence
        };
        self.cancel_text_cursor();
        self.commands.paused = None;
        self.commands.say_all = Some(SayAll {
            traversal: TraversalStream::new_item(destination),
            following: cursor.unwrap_or(AT_CURSOR),
            waiting_order: None,
            refused: None,
            granularity,
            sounded: say_all_skip::SoundedParts::starting(&destination, cursor.unwrap_or(0)),
            rest: None,
            asked_rest: None,
            asked_again: false,
            said_again: false,
            sentence_end: None,
        });
        self.commands.first_part = FirstPart::Awaited;
        self.request_line_say_all();
        Ok(())
    }

    /// requests the next line if there is no other text request in flight.
    pub(super) fn request_line_say_all(&mut self) {
        let granularity = self
            .commands
            .say_all
            .as_ref()
            .map_or(TextGranularity::Line, |say| say.granularity);
        self.request_text_say_all(granularity);
    }

    /// assembles the full focus from the mirror and says it: that is «where am I».
    fn say_where_i_am(&mut self) -> Result<(), Box<dyn Error>> {
        if !self.assemble_where_i_am() {
            return self.say_command_notice(CommandNotice::NoFocus);
        }
        self.commands.cause = self.origin_state.of_source(self.indicator.now_ns());
        self.say_response_command(self.commands.cause)?;
        self.add_line_of_paragraph();
        Ok(())
    }

    /// assembles in the buffer the full focus with what the mirror knows, without requesting
    /// anything from the bus.
    fn assemble_where_i_am(&mut self) -> bool {
        self.phrase.clear();
        let (service, language) = (self.live.service_ref(), self.voice.language());
        // a label may be of a password since its name was asked
        self.announcement.relations.leave_private(service, language);
        let mirror = service.mirror();
        let Some(id) = mirror.id_de(self.bus.as_str(), self.file_path.as_str()) else {
            return false;
        };
        let length = infrastructure_atspi::navigation_target::ancestors_in(
            mirror,
            id,
            &mut self.ancestors_current,
        );
        let mut ids = [id; domain::MAXIMUM_ANCESTORS];
        ids[..length].copy_from_slice(&self.ancestors_current[..length]);
        let panel = super::overview::panel_en(mirror, &ids[..length], self.bus.as_str());
        write_ancestors(
            &mut self.phrase,
            &ids[..length],
            mirror,
            AncestorPresentation {
                overview: panel,
                announced_overview: None,
                include_child_count: false,
            },
            language,
        );
        let Some(accessible_object) =
            object_of_mirror(service, self.bus.as_str(), self.file_path.as_str())
        else {
            return false;
        };
        let names = (mirror, &self.announcement.relations);
        let _ = write_focus(
            &mut self.phrase,
            super::inverse_label::spoken_name(names, panel, &accessible_object, language),
            accessible_object.role,
            language,
        );
        let has_old_states = self.focus_has_old_states();
        let continuation = &mut self.commands.continuation;
        write_details(continuation, accessible_object, has_old_states, language);
        if !self.commands.continuation.is_empty() {
            let _ = self.phrase.write_str(", ");
            let _ = self.phrase.write_str(self.commands.continuation.as_str());
        }
        super::related_context::add_context(&mut self.phrase, mirror, id, language);
        !self.phrase.is_empty()
    }
}

// Write what an object has apart from its name and its role.
fn write_details<const N: usize>(
    destination: &mut TextFixed<N>,
    accessible_object: domain::AccessibleObject<'_>,
    hides_states: bool,
    language: messages::language::SessionLanguage,
) {
    destination.clear();
    let segment_collection =
        SegmentsPresentation::<CAPACITY_SEGMENTS>::populate(&[], accessible_object);
    let spoken = FocusParts {
        hides_states,
        ..FocusParts::BOTH
    };
    // a fixed text never returns an error
    let _ = write_focus_continuation(
        destination,
        &segment_collection,
        accessible_object,
        spoken,
        language,
    );
}

#[cfg(test)]
mod test_suite {
    use domain::{ClassAnnouncement, Priority, priority_of};

    #[test]
    fn commands_use_their_class_priority() {
        // «where am I» interrupts and say-all lines are queued
        assert_eq!(
            priority_of(ClassAnnouncement::WhereIAm),
            Priority::Interrupt
        );
        assert_eq!(priority_of(ClassAnnouncement::SayAll), Priority::Enqueue);
    }
}
