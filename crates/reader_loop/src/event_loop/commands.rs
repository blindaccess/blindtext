//! the reader's commands that come through its shortcuts (f11.015 to f11.017).
//!
//! - say all from the position: in an object with text it requests the lines from the cursor
//!   through the same asynchronous cursor request, queues them and waits for one to start sounding
//!   before requesting the next, so there is never more than one line ahead of the one sounding.
//! - where am I: assembles the full focus from the mirror (ancestors, name, role, states with their
//!   absences, position and description) and says it all at once.
//! - exit: says «Lector cerrado.», waits for it to sound, and lets the run finish the normal way,
//!   which releases the captures and unregisters the events.

use crate::LoopError;
use std::fmt::Write as _;
use std::time::Instant;

use crate::applications::RequestStream;
use accessible_mirror::navigation_target::ancestors_in;
use application_layer::{
    continuous_reading::ReadingCourse,
    held_speech::HeldSpeech,
    known_objects::{
        related_context::add_context,
        shell::panel_in,
        text_field::{allows_reading, current_object},
    },
    spoken_focus::AncestorChain,
    voice_port::OrderOfReading,
};
use domain::{
    CAPACITY_SEGMENTS, ObjectAddress, ReaderCommand, SegmentsPresentation, TextFixed,
    TextGranularity, say_if_cut,
};
use messages::command_notice::CommandNotice;
use messages::screen_reader::sentence_cut;
use messages::speak_focus::{FocusParts, write_focus, write_focus_continuation};

use super::continuous_reading::WebSayAll;
use super::focus_text::{AncestorPresentation, write_ancestors};
use super::{CAPACITY_TEXT, ReaderLoop, desk::Desk};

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

/// the state of the commands that lives in the loop.
pub(super) struct CommandState {
    pub character_attributes: super::character_attributes::AttributesCharacter,
    pub(super) review: super::audit::Review,
    pub(super) sleeping_apps: super::application_sleep::SleepingApps,
    pub(super) navigation: object_navigation::Navigator,
    /// what remains of say-all from the position, if it is running (f11.015).
    pub say_all: Option<SayAll>,
    pub(super) web_say_all: Option<super::continuous_reading::WebSayAll>,
    pub(super) say_all_on_page_load: bool,
    /// say-all cut by a key, in case it needs to skip forward or back (f20.010).
    pub paused: Option<say_all_skip::PausedSayAll>,
    pub query_stream: RequestStream,
    /// What Control silenced, until it goes on or is forgotten.
    pub held: Option<HeldSpeech<Box<WebSayAll>>>,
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
    pub candidate_reverse: Option<ObjectAddress>,
    pub loading: super::document_load::DocumentLoad,
    /// the focus data for «where am I», in a separate buffer (f11.016).
    pub continuation: TextFixed<CAPACITY_TEXT>,
    /// cause of the command announcements, for the journal.
    pub cause: u32,
    /// closing the reader with its shortcut was requested (f11.017).
    pub exit_request: Option<Instant>,
    /// Caps Lock and Num Lock, to say when they change.
    pub lock_keys: application_layer::lock_keys::LockKeys,
    /// The voice that speaks and the one that the key goes over.
    pub voice: voice_choice::VoiceChoice,
    /// resolves the shortcuts for each key; if they could not be assembled, there are no shortcuts.
    pub shortcuts: Option<application_layer::reader_keys::ProcessorShortcuts<'static>>,
}

impl CommandState {
    // The connection was lost, and with it every object of the review and of the navigator.
    pub(super) fn leave_connection(&mut self, desk: &mut Desk) {
        self.review.cancel_structural_background(desk);
        self.review.discard_audit(desk);
        self.review.positions = super::audit::WebPositions::default();
        self.navigation.discard_object_navigation(desk);
    }

    // Leave the questions about a table that belonged to the focus before.
    pub(super) fn leave_table(&mut self, desk: &mut Desk) {
        self.navigation.cancel_table_navigation(desk);
    }

    /// empty state, with its buffer already reserved.
    pub(super) fn new() -> Self {
        Self {
            character_attributes: super::character_attributes::AttributesCharacter::new(),
            review: super::audit::Review::default(),
            sleeping_apps: super::application_sleep::SleepingApps::default(),
            navigation: object_navigation::Navigator::default(),
            say_all: None,
            web_say_all: None,
            say_all_on_page_load: false,
            paused: None,
            held: None,
            query_stream: RequestStream::default(),
            stream_lookup: None,
            window_title: window_title::TitleRequest::new(),
            link: link_destination::LinkRequest::new(),
            selection: selection_current::SelectionRequest::new(),
            extents: size_position::ExtentsRequest::new(),
            actions: action_list::ActionsRequest::new(),
            last_where_i_am: None,
            last_time: None,
            stream_pending: false,
            first_part: FirstPart::NotAwaited,
            candidate_reverse: None,
            loading: super::document_load::DocumentLoad::default(),
            continuation: TextFixed::new(),
            cause: 0,
            exit_request: None,
            lock_keys: application_layer::lock_keys::LockKeys::default(),
            voice: voice_choice::VoiceChoice::default(),
            shortcuts: application_layer::reader_keys::processor_for(domain::ReaderKey::Insert)
                .ok(),
        }
    }
}

/// Whether the user has asked to say all and nothing of it has been said yet.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum FirstPart {
    Awaited,
    NotAwaited,
    /// Something was said, and then the application stopped answering.
    Broken,
}

/// A reading of the text of the focus, and what the voice does with its last part.
pub(super) struct SayAll {
    pub course: ReadingCourse<ObjectAddress>,
    pub waiting_order: Option<OrderOfReading>,
    /// The text that the voice had no room for.
    pub refused: Option<say_all_text::RefusedText>,
}

impl ReaderLoop {
    /// executes the command that resolved a reader shortcut.
    pub(super) fn execute_command(
        &mut self,
        reader_command: ReaderCommand,
    ) -> Result<(), LoopError> {
        self.forget_other_presses(reader_command);
        let focus = self.focus_current();
        let navigator = &mut self.commands.navigation;
        if let Some(answer) =
            navigator.execute_table_navigation(&mut self.desk, focus, reader_command)
        {
            return self.give(answer);
        }
        if let Some(direction) = object_navigation::ObjectMove::from_command(reader_command) {
            let answer = navigator.navigate_object(&mut self.desk, direction);
            return self.give(answer);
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
    fn execute_shortcut(&mut self, reader_command: ReaderCommand) -> Result<(), LoopError> {
        match reader_command {
            ReaderCommand::ToggleModeNavigationANDModeFocus => self.toggle_web_navigation(),
            ReaderCommand::SayAllFromThePosition => self.start_say_all(),
            ReaderCommand::WhereIAmBasic => self.say_where_i_am_pressed(),
            ReaderCommand::ReadAttributesOfCharacter => self.request_attributes_character(),
            ReaderCommand::ExitOfReader => self.close_per_shortcut(),
            ReaderCommand::ChangeOfVoice => self.choose_next_voice(),
            ReaderCommand::Activate => {
                let focus = self.focus_current();
                let navigator = &mut self.commands.navigation;
                let answer = navigator.activate_navigated_object(&mut self.desk, focus);
                self.give(answer)
            }
            _ => self.execute_window_command(reader_command),
        }
    }

    /// says everything from the cursor if the focus has text; otherwise it says the full focus.
    fn start_say_all(&mut self) -> Result<(), LoopError> {
        if !allows_reading(
            self.desk.live.service_ref().mirror(),
            self.desk.bus.as_str(),
            self.desk.path.as_str(),
        ) {
            return self.say_where_i_am();
        }
        let Some(destination) = ObjectAddress::from_reference(self.text_source()) else {
            return self.say_command_notice(CommandNotice::Unavailable);
        };
        let cursor = self.cursor_text.cursor;
        let granularity = if self.programming_text() {
            TextGranularity::Line
        } else {
            TextGranularity::Sentence
        };
        self.cancel_text_cursor();
        self.commands.paused = None;
        self.commands.say_all = Some(SayAll {
            course: ReadingCourse::starting(destination, cursor, granularity),
            waiting_order: None,
            refused: None,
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
            .map_or(TextGranularity::Line, |say| say.course.text.unit());
        self.request_text_say_all(granularity);
    }

    /// assembles the full focus from the mirror and says it: that is «where am I».
    fn say_where_i_am(&mut self) -> Result<(), LoopError> {
        if !self.assemble_where_i_am() {
            return self.say_command_notice(CommandNotice::NoFocus);
        }
        self.commands.cause = self.desk.causes.of_source(self.desk.marker.now_ns());
        self.say_response_command(self.commands.cause)?;
        self.add_line_of_paragraph();
        Ok(())
    }

    /// assembles in the buffer the full focus with what the mirror knows, without requesting
    /// anything from the bus.
    fn assemble_where_i_am(&mut self) -> bool {
        // the object of before may still be there, and the user is not in it
        if self.has_lost_focus() {
            return false;
        }
        self.desk.phrase.clear();
        let (service, language) = (self.desk.live.service_ref(), self.desk.language);
        // a label may be of a password since its name was asked
        self.announcement.relations.leave_private(service, language);
        let mirror = service.mirror();
        let Some(id) = mirror.id_of(self.desk.bus.as_str(), self.desk.path.as_str()) else {
            return false;
        };
        let chain = AncestorChain::read(|ids| ancestors_in(mirror, id, ids));
        let panel = panel_in(mirror, chain.as_slice(), self.desk.bus.as_str());
        write_ancestors(
            &mut self.desk.phrase,
            chain.as_slice(),
            mirror,
            AncestorPresentation {
                overview: panel,
                announced_overview: None,
                include_child_count: false,
            },
            language,
        );
        let Some(accessible_object) =
            current_object(mirror, self.desk.bus.as_str(), self.desk.path.as_str())
        else {
            return false;
        };
        let names = (mirror, &self.announcement.relations);
        let _ = write_focus(
            &mut self.desk.phrase,
            super::inverse_label::spoken_name(names, panel, &accessible_object, language),
            accessible_object.role,
            language,
        );
        let has_old_states = self.focus_has_old_states();
        let continuation = &mut self.commands.continuation;
        write_details(continuation, accessible_object, has_old_states, language);
        if !continuation.is_empty() {
            let _ = write!(self.desk.phrase, ", {}", continuation.as_str());
        }
        // a number that was cut would be another one
        say_if_cut(&mut self.desk.phrase, sentence_cut(language));
        add_context(&mut self.desk.phrase, mirror, id, language);
        !self.desk.phrase.is_empty()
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
