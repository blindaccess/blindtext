//! Asynchronous jump of Say all to the next object in the flow.

use std::error::Error;
use std::time::Instant;

use application_layer::continuous_reading::NextStep;
use domain::{DirectionStream, ObjectAddress, Role, State, TextFixed, TextGranularity};
use infrastructure_atspi::generated::constants::INTERFACE_ORG_A11Y_ATSPI_TEXT;
use infrastructure_atspi::input_event::ReferenceObject;
use infrastructure_atspi::mirror::{Mirror, sibling_next, table::option_flags};
use infrastructure_atspi::service::{BatchFocus, StateBatchFocus, StateStream};
use infrastructure_speech::ErrorEngineSpeech;

use super::super::speech_output::{EventOrderSpeech, OrderOfReading, TurnOfReading};
use super::commands::FirstPart;
use super::{CAPACITY_REFERENCE, ReaderLoop};

mod web_say_all;

pub(super) use web_say_all::WebSayAll;

// Keep one unresolved reading destination until its role arrives.
pub(super) struct StreamLookup {
    destination: ObjectAddress,
    batch: BatchFocus,
}

impl ReaderLoop {
    // Advance the active reading source from the same speech order.
    pub(super) fn advance_say_all(
        &mut self,
        event: Option<EventOrderSpeech>,
    ) -> Result<(), Box<dyn Error>> {
        self.advance_object_reading(event)?;
        self.advance_web_say_all(event)
    }

    // Continue the object stream when a speech order starts or fails.
    fn advance_object_reading(
        &mut self,
        event: Option<EventOrderSpeech>,
    ) -> Result<(), Box<dyn Error>> {
        if self.commands.stream_pending {
            self.advance_stream_of_reading();
            return Ok(());
        }
        let Some(say) = self.commands.say_all.as_mut() else {
            return Ok(());
        };
        if let Some(refused) = say.refused.take() {
            return self.offer_again(&refused);
        }
        let Some(order) = say.waiting_order.as_ref() else {
            return Ok(());
        };
        if !self.voice.reading_current(order) {
            self.commands.say_all = None;
            return Ok(());
        }
        if let Some(end) = event.and_then(|event| order.end_of_wait(event)) {
            say.waiting_order = None;
            if self.repeats_part(end)? {
                self.request_line_say_all();
                return Ok(());
            }
            let is_single_line = self.has_read_the_line();
            self.restore_reading_granularity();
            self.request_after(is_single_line);
        }
        Ok(())
    }

    // Scope continuous code speech to the focused editor itself.
    pub(super) fn programming_say_all(&self) -> bool {
        self.programming_text()
            && self.commands.say_all.as_ref().is_some_and(|say| {
                let source = say.course.object().as_reference();
                source.sender == self.bus.as_str() && source.file_path == self.file_path.as_str()
            })
    }

    // Try sentences again after a line, except in a code editor.
    pub(super) fn restore_reading_granularity(&mut self) {
        let programming = self.programming_say_all();
        if let Some(say) = self.commands.say_all.as_mut() {
            say.course.text.read_by(if programming {
                TextGranularity::Line
            } else {
                TextGranularity::Sentence
            });
        }
    }

    // Queue one line and record the order used by both reading paths.
    pub(super) fn enqueue_reading_line(
        &mut self,
        cause: u32,
    ) -> Result<TurnOfReading, Box<dyn Error>> {
        self.voice.assign_cause(cause);
        match self.voice.continue_reading(self.phrase.as_str()) {
            Ok(turn) => {
                if matches!(turn, TurnOfReading::Taken(_)) {
                    self.journal.note(cause, self.phrase.as_str());
                    self.awaited.note_order(Instant::now());
                }
                Ok(turn)
            }
            Err(ErrorEngineSpeech::TextLong | ErrorEngineSpeech::TextWithNul) => {
                self.counters.declined_items += 1;
                Ok(TurnOfReading::Ended)
            }
            Err(error) => Err(error.into()),
        }
    }

    /// Does what the reading needs next.
    pub(super) fn take_reading_step(&mut self, step: NextStep) {
        match step {
            NextStep::Ask(granularity) => self.request_text_say_all(granularity),
            NextStep::AfterText => self.request_after_of_text(),
            NextStep::NextObject => self.request_next_object(),
            NextStep::Break => self.break_say_all(),
        }
    }

    /// Goes on after a text that was not said, or that was said by parts.
    pub(super) fn request_after_of_text(&mut self) {
        let is_single_line = self.has_read_the_line();
        self.request_after(is_single_line);
    }

    // The next text of the object, or the next object after its only line.
    fn request_after(&mut self, is_single_line: bool) {
        if is_single_line {
            self.request_next_object();
        } else {
            self.request_line_say_all();
        }
    }

    // A single current line already exhausts the object even if the provider has not answered EOF.
    fn has_read_the_line(&self) -> bool {
        let mirror = self.live.service_ref().mirror();
        let say = self.commands.say_all.as_ref();
        say.filter(|say| say.course.text.is_after_a_line())
            .map(|say| say.course.object().as_reference())
            .and_then(|object| mirror.id_of(object.sender, object.file_path))
            .and_then(|id| mirror.accessible_object(id))
            .is_some_and(|view| {
                !view.defunct()
                    && !view.obsolete(option_flags::OBSOLETE_STATES)
                    && view.states.includes(State::ALine)
            })
    }

    /// Requests the continuation of the last object without moving the real focus.
    pub(super) fn request_next_object(&mut self) {
        let Some(say) = self.commands.say_all.as_ref() else {
            return;
        };
        let outcome = self.live.service().start_stream(
            &mut self.commands.query_stream,
            say.course.object().as_reference(),
            DirectionStream::Forward,
        );
        self.commands.stream_pending = outcome.is_ok();
        if !self.commands.stream_pending {
            self.break_say_all();
        }
    }

    pub(super) fn advance_stream_of_reading(&mut self) {
        if self.commands.stream_lookup.is_some() {
            self.advance_stream_lookup();
            return;
        }
        if self.commands.candidate_reverse.is_some() {
            self.advance_from();
            return;
        }
        let mut bus = TextFixed::<CAPACITY_REFERENCE>::new();
        let mut path = TextFixed::<CAPACITY_REFERENCE>::new();
        let current_status = self.live.service().advance_stream(
            &mut self.commands.query_stream,
            &mut bus,
            &mut path,
        );
        let destination = ObjectAddress::from_reference(ReferenceObject {
            sender: bus.as_str(),
            file_path: path.as_str(),
        });
        match current_status {
            Ok(StateStream::InProgress) => {}
            Ok(StateStream::Found) => match destination {
                Some(destination) => self.read_destination(&destination),
                None => self.break_say_all(),
            },
            Ok(StateStream::WithoutStream) => self.request_from(),
            Ok(StateStream::Unsuccessful) | Err(_) => self.break_say_all(),
        }
    }

    fn request_from(&mut self) {
        let candidate = self.commands.say_all.as_ref().and_then(|say| {
            object_next(
                self.live.service_ref().mirror(),
                say.course.object().as_reference(),
            )
        });
        let Some(candidate) = candidate else {
            self.end_say_all();
            return;
        };
        let outcome = self.live.service().start_stream(
            &mut self.commands.query_stream,
            candidate.as_reference(),
            DirectionStream::Back,
        );
        if outcome.is_ok() {
            self.commands.candidate_reverse = Some(candidate);
        } else {
            self.break_say_all();
        }
    }

    fn advance_from(&mut self) {
        let Some(say) = self.commands.say_all.as_ref() else {
            self.cut_say_all();
            return;
        };
        let current_status = self.live.service().confirm_stream_from(
            &mut self.commands.query_stream,
            say.course.object().as_reference(),
        );
        match current_status {
            Ok(StateStream::InProgress) => {}
            Ok(StateStream::Found) => {
                self.read_reverse_current();
            }
            Ok(StateStream::WithoutStream) => self.end_say_all(),
            Ok(StateStream::Unsuccessful) | Err(_) => self.break_say_all(),
        }
    }

    fn read_reverse_current(&mut self) {
        let current_state = self.commands.say_all.as_ref().and_then(|say| {
            object_next(
                self.live.service_ref().mirror(),
                say.course.object().as_reference(),
            )
        });
        if let Some(destination) = self.commands.candidate_reverse.take()
            && current_state.as_ref() == Some(&destination)
        {
            self.read_destination(&destination);
        } else {
            self.break_say_all();
        }
    }

    // Load a missing role before following a provider relation.
    fn read_destination(&mut self, destination: &ObjectAddress) {
        let reference = destination.as_reference();
        let mirror = self.live.service_ref().mirror();
        if mirror
            .id_of(reference.sender, reference.file_path)
            .and_then(|id| mirror.accessible_object(id))
            .is_some_and(|view| !view.obsolete(option_flags::OBSOLETE_ROLE))
        {
            self.read_resolved_destination(destination);
            return;
        }
        let service = self.live.service();
        let Ok(batch) = service.start_batch_focus(reference.sender, reference.file_path) else {
            self.break_say_all();
            return;
        };
        self.commands.stream_lookup = Some(Box::new(StreamLookup {
            destination: *destination,
            batch,
        }));
    }

    // Finish one metadata request without retrying an unresolved role.
    fn advance_stream_lookup(&mut self) {
        let Some(mut lookup) = self.commands.stream_lookup.take() else {
            return;
        };
        match self.live.service().advance_batch_focus(&mut lookup.batch) {
            Ok(StateBatchFocus::InProgress) => self.commands.stream_lookup = Some(lookup),
            Ok(StateBatchFocus::Completed(_)) => {
                self.read_resolved_destination(&lookup.destination);
            }
            Err(_) => self.break_say_all(),
        }
    }

    // Continue only after checking the destination type.
    fn read_resolved_destination(&mut self, destination: &ObjectAddress) {
        self.commands.stream_pending = false;
        let destination_type =
            classify_destination(self.live.service_ref().mirror(), destination.as_reference());
        let Some(say) = self.commands.say_all.as_mut() else {
            return;
        };
        if !say.course.enter(*destination) {
            self.end_say_all();
            return;
        }
        match destination_type {
            DestinationReading::Animation => self.request_next_object(),
            DestinationReading::TextContent => self.request_line_say_all(),
            DestinationReading::Password => self.cut_say_all(),
        }
    }

    // A key, another focus or the loss of the bus ends the reading, so nobody waits for its reason.
    pub(super) fn leave_say_all(&mut self) {
        self.commands.first_part = FirstPart::NotAwaited;
        self.cut_say_all();
    }

    // The application stopped answering. Whoever listens does not have to take it for the end.
    pub(super) fn break_say_all(&mut self) {
        self.cut_say_all();
        if self.commands.first_part == FirstPart::NotAwaited {
            self.commands.first_part = FirstPart::Broken;
        }
    }

    pub(super) fn cut_say_all(&mut self) {
        self.cancel_web_say_all();
        self.commands.say_all = None;
        self.commands.candidate_reverse = None;
        if let Some(mut lookup) = self.commands.stream_lookup.take() {
            self.live.service().cancel_batch_focus(&mut lookup.batch);
        }
        if self.commands.stream_pending {
            self.commands.stream_pending = false;
            self.live
                .service()
                .cancel_stream(&mut self.commands.query_stream);
        }
        if self.spoken_text.say_everything {
            self.cancel_text_cursor();
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DestinationReading {
    TextContent,
    Animation,
    Password,
}

fn classify_destination(mirror: &Mirror, reference: ReferenceObject<'_>) -> DestinationReading {
    let view = mirror
        .id_of(reference.sender, reference.file_path)
        .and_then(|id| mirror.accessible_object(id));
    let Some(view) = view else {
        return DestinationReading::TextContent;
    };
    if view.role == Role::FieldOfPassword {
        return DestinationReading::Password;
    }
    let project_data = option_flags::OBSOLETE_STATES
        | option_flags::OBSOLETE_INTERFACES
        | option_flags::OBSOLETE_ROLE;
    if view.role == Role::Animation
        && !view.defunct()
        && !view.obsolete(project_data)
        && view.states.includes(State::Animated)
        && !view.interfaces.has(INTERFACE_ORG_A11Y_ATSPI_TEXT)
    {
        DestinationReading::Animation
    } else {
        DestinationReading::TextContent
    }
}

fn object_next(mirror: &Mirror, origin_state: ReferenceObject<'_>) -> Option<ObjectAddress> {
    let id = mirror.id_of(origin_state.sender, origin_state.file_path)?;
    let sibling = sibling_next(mirror, id)?;
    let (sender, file_path) = mirror.reference(sibling)?;
    ObjectAddress::from_reference(ReferenceObject { sender, file_path })
}
