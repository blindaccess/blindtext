//! Asynchronous jump of Say all to the next object in the flow.

use std::error::Error;
use std::time::Instant;

use domain::{DirectionStream, Role, State};
use infrastructure_atspi::generated::constants::INTERFACE_ORG_A11Y_ATSPI_TEXT;
use infrastructure_atspi::input_event::ReferenceObject;
use infrastructure_atspi::mirror::{Mirror, sibling_next, table::option_flags};
use infrastructure_atspi::service::{
    BatchFocus, RequestText, StateBatchFocus, StateStream, TextGranularity,
};
use infrastructure_speech::ErrorEngineSpeech;

use super::super::speech_output::{EndOfWait, EventOrderSpeech, OrderOfReading, TurnOfReading};
use super::ReaderLoop;
use super::commands::{AT_CURSOR, FirstPart, SayAll};
use super::relations::Destination;

mod web_say_all;

pub(super) use web_say_all::WebSayAll;

// Keep one unresolved reading destination until its role arrives.
pub(super) struct StreamLookup {
    destination: Destination,
    batch: BatchFocus,
}

impl SayAll {
    // Where the text that has just arrived was asked.
    pub(super) const fn place(&self, request: &RequestText) -> i32 {
        match self.following {
            AT_CURSOR => request.offset(),
            following => following,
        }
    }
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
            if end == EndOfWait::LeftOut {
                self.repeat_left_out();
                return Ok(());
            }
            let (start, _) = self.spoken_text.request.range_extent();
            say.sounded.note(
                say.traversal.current_item(),
                start,
                say.asked_rest.is_some(),
            );
            let granularity = say.granularity;
            self.restore_reading_granularity();
            self.request_after_of(granularity);
        }
        Ok(())
    }

    // Scope continuous code speech to the focused editor itself.
    pub(super) fn programming_say_all(&self) -> bool {
        self.programming_text()
            && self.commands.say_all.as_ref().is_some_and(|say| {
                let source = say.traversal.current_item().reference();
                source.sender == self.bus.as_str() && source.file_path == self.file_path.as_str()
            })
    }

    // Try sentences again after a line, except in a code editor.
    pub(super) fn restore_reading_granularity(&mut self) {
        let programming = self.programming_say_all();
        if let Some(say) = self.commands.say_all.as_mut() {
            say.granularity = if programming {
                TextGranularity::Line
            } else {
                TextGranularity::Sentence
            };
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
                    self.last_order = Instant::now();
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

    /// Goes on after a text that was not said, or that was said by parts.
    pub(super) fn request_after_of_text(&mut self) {
        let granularity = self.commands.say_all.as_ref().map(|say| say.granularity);
        self.request_after_of(granularity.unwrap_or(TextGranularity::Sentence));
    }

    /// A single current line already exhausts the object even if the provider has not answered EOF.
    /// A sentence does not, because the line may have more.
    fn request_after_of(&mut self, granularity: TextGranularity) {
        let a_line = granularity == TextGranularity::Line
            && self.commands.say_all.as_ref().is_some_and(|say| {
                if say.rest.is_some() {
                    return false;
                }
                let mirror = self.live.service_ref().mirror();
                let current_item = say.traversal.current_item().reference();
                mirror
                    .id_de(current_item.sender, current_item.file_path)
                    .and_then(|id| mirror.accessible_object(id))
                    .is_some_and(|view| {
                        !view.defunct()
                            && !view.obsolete(option_flags::OBSOLETE_STATES)
                            && view.states.includes(State::ALine)
                    })
            });
        if a_line {
            self.request_next_object();
        } else {
            self.request_line_say_all();
        }
    }

    /// Requests the continuation of the last object without moving the real focus.
    pub(super) fn request_next_object(&mut self) {
        let Some(say) = self.commands.say_all.as_ref() else {
            return;
        };
        let outcome = self.live.service().start_stream(
            &mut self.commands.query_stream,
            say.traversal.current_item().reference(),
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
        let mut destination = Destination::new_item();
        let current_status = self.live.service().advance_stream(
            &mut self.commands.query_stream,
            &mut destination.bus,
            &mut destination.file_path,
        );
        match current_status {
            Ok(StateStream::InProgress) => {}
            Ok(StateStream::Found) => self.read_destination(&destination),
            Ok(StateStream::WithoutStream) => self.request_from(),
            Ok(StateStream::Unsuccessful) | Err(_) => self.break_say_all(),
        }
    }

    fn request_from(&mut self) {
        let candidate = self.commands.say_all.as_ref().and_then(|say| {
            object_next(
                self.live.service_ref().mirror(),
                say.traversal.current_item().reference(),
            )
        });
        let Some(candidate) = candidate else {
            self.end_say_all();
            return;
        };
        let outcome = self.live.service().start_stream(
            &mut self.commands.query_stream,
            candidate.reference(),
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
            say.traversal.current_item().reference(),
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
                say.traversal.current_item().reference(),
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
    fn read_destination(&mut self, destination: &Destination) {
        let reference = destination.reference();
        let mirror = self.live.service_ref().mirror();
        if mirror
            .id_de(reference.sender, reference.file_path)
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
    fn read_resolved_destination(&mut self, destination: &Destination) {
        self.commands.stream_pending = false;
        let destination_type =
            classify_destination(self.live.service_ref().mirror(), destination.reference());
        let Some(say) = self.commands.say_all.as_mut() else {
            return;
        };
        if !say.traversal.approve(*destination) {
            self.end_say_all();
            return;
        }
        say.following = 0;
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
        .id_de(reference.sender, reference.file_path)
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

fn object_next(mirror: &Mirror, origin_state: ReferenceObject<'_>) -> Option<Destination> {
    let id = mirror.id_de(origin_state.sender, origin_state.file_path)?;
    let sibling = sibling_next(mirror, id)?;
    let (sender, file_path) = mirror.reference(sibling)?;
    Destination::desde(ReferenceObject { sender, file_path })
}
