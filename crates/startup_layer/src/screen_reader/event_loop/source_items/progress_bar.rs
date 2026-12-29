//! Announces progress bars of the active application between voice commands.

use std::error::Error;
use std::fmt::Write as _;
use std::time::Instant;

use domain::{
    ClassAnnouncement, ObjectAddress, ObjectId, ProgressPercent, Role, State, TextFixed, say_if_cut,
};
use infrastructure_atspi::input_event::ReferenceObject;
use infrastructure_atspi::mirror::Mirror;
use infrastructure_atspi::mirror::table::option_flags;
use infrastructure_atspi::service::{
    BatchFocus, ProgressResponse, RequestProgress, StateBatchFocus,
};
use messages::progress_bar::{CAPACITY_LABEL, write_progress};
use messages::screen_reader::name_cut;
use messages::speak_focus::CAPACITY_PHRASE_FOCUS;

use super::super::ReaderLoop;
use application_layer::progress_watch::{ProgressValue, ProgressWatch};
use application_layer::waiting_speech::Scope;

/// Keeps at most one request. Which bar goes next, and what is said, is decided by the watch.
pub(in super::super) struct ProgressBars {
    request: RequestProgress,
    /// The question about a bar that may have become something else.
    card: Box<BatchFocus>,
    pending: Option<Asked>,
    watch: ProgressWatch,
}

/// What was asked about a bar.
#[derive(Clone, Copy)]
enum Asked {
    Card(ObjectId),
    Value(ObjectId),
}

impl ProgressBars {
    // Reserves memory when mounting the reader.
    pub(in super::super) fn new() -> Self {
        Self {
            request: RequestProgress::new(),
            card: Box::new(BatchFocus::new()),
            pending: None,
            watch: ProgressWatch::default(),
        }
    }
}

impl ReaderLoop {
    /// Remembers the last value change of a bar in the active application.
    pub(super) fn collect_progress_event(&mut self) {
        let mirror = self.live.service_ref().mirror();
        let active_bus = self.bus.as_str();
        for (event, _) in self.verification_batch.displayable() {
            if (
                event.class_kind,
                event.value_type,
                event.detail,
                event.accessible_object.sender,
            ) != ("Object", "PropertyChange", "accessible-value", active_bus)
            {
                continue;
            }
            if let Some(object) = visible_bar(mirror, event.accessible_object) {
                self.announcement.progress.watch.enqueue(object);
            }
        }
    }

    /// Collects a measurement before requesting the next, so as not to restart each query in a
    /// burst.
    pub(super) fn advance_progress_bar(&mut self) -> Result<(), Box<dyn Error>> {
        match self.announcement.progress.pending {
            Some(Asked::Value(object)) => self.collect_progress_value(object)?,
            Some(Asked::Card(object)) => self.collect_progress_card(object),
            None => {}
        }
        let progress = &mut self.announcement.progress;
        if progress.pending.is_none()
            && let Some(object) = progress.watch.next_bar(Instant::now())
        {
            self.ask_progress(object);
        }
        Ok(())
    }

    // Ask for the value of a bar, or first what it is when its role is in doubt.
    fn ask_progress(&mut self, object: ObjectId) {
        let service = self.live.service();
        let progress = &mut self.announcement.progress;
        let mirror = service.mirror();
        let Some(destination) = progress_source(mirror, object, self.bus.as_str()) else {
            return;
        };
        let source = destination.as_reference();
        if role_in_doubt(mirror, object) {
            let sent =
                service.send_patient_focus(&mut progress.card, source.sender, source.file_path);
            progress.pending = sent.is_ok().then_some(Asked::Card(object));
        } else {
            let sent = service.start_progress(&mut progress.request, source);
            progress.pending = sent.is_ok().then_some(Asked::Value(object));
        }
        if progress.pending.is_none() {
            progress.watch.ask_later(object, Instant::now());
        }
    }

    // Once its card has come, ask for the value of a bar that still is one.
    fn collect_progress_card(&mut self, object: ObjectId) {
        let service = self.live.service();
        let progress = &mut self.announcement.progress;
        if matches!(
            service.advance_batch_focus(&mut progress.card),
            Ok(StateBatchFocus::InProgress)
        ) {
            return;
        }
        progress.pending = None;
        if !role_in_doubt(service.mirror(), object) {
            self.ask_progress(object);
        }
    }

    /// Discards bar results for bars that are no longer in the active application.
    fn collect_progress_value(&mut self, object: ObjectId) -> Result<(), Box<dyn Error>> {
        let service = self.live.service();
        let progress = &mut self.announcement.progress;
        if progress_source(service.mirror(), object, self.bus.as_str()).is_none() {
            service.cancel_progress(&mut progress.request);
            progress.pending = None;
            return Ok(());
        }
        let result = service.advance_progress(&mut progress.request);
        if matches!(result, Ok(ProgressResponse::InProgress)) {
            return Ok(());
        }
        service.cancel_progress(&mut progress.request);
        progress.pending = None;
        let Ok(ProgressResponse::Measured(percent)) = result else {
            return Ok(());
        };
        // It may have become something else meanwhile, so it is asked again from the beginning.
        if role_in_doubt(service.mirror(), object) {
            progress.watch.enqueue(object);
            return Ok(());
        }
        if progress.watch.admit(ProgressValue {
            object,
            percent,
            time: Instant::now(),
        }) && !self.speak_progress(object, percent)?
        {
            self.announcement.progress.watch.put_off(object, percent);
        }
        Ok(())
    }

    /// Queues the voice and a tone that accompanies the progress.
    fn speak_progress(
        &mut self,
        object: ObjectId,
        percent: ProgressPercent,
    ) -> Result<bool, Box<dyn Error>> {
        // A long name leaves room for the number, which is what changed.
        let mut name = TextFixed::<CAPACITY_LABEL>::new();
        let view = self.live.service_ref().mirror().accessible_object(object);
        let known = view.and_then(|view| view.as_domain().object_name);
        let _ = name.write_str(known.unwrap_or_default());
        say_if_cut(&mut name, name_cut(self.voice.language()));
        let mut text = TextFixed::<CAPACITY_PHRASE_FOCUS>::new();
        let _ = write_progress(
            &mut text,
            Some(name.as_str()),
            percent,
            self.voice.language(),
        );
        self.voice.arm_progress_tone(percent);
        // if it has to wait, it is not said over another application
        let mirror = self.live.service_ref().mirror();
        let scope = mirror
            .reference(object)
            .map_or(Scope::Anywhere, |(sender, _)| Scope::of_application(sender));
        self.speak_in(scope, text.as_str(), ClassAnnouncement::AnnouncementPolite)
    }

    /// Cancels the reading of the connection that was lost.
    pub(super) fn discard_progress_bars(&mut self) {
        let progress = &mut self.announcement.progress;
        let service = self.live.service();
        service.cancel_progress(&mut progress.request);
        service.cancel_batch_focus(&mut progress.card);
        progress.pending = None;
        progress.watch.clear();
    }
}

/// Validates the bar's role and state before querying the value.
fn visible_bar(mirror: &Mirror, source: ReferenceObject<'_>) -> Option<ObjectId> {
    let object = mirror.id_of(source.sender, source.file_path)?;
    let view = mirror.accessible_object(object)?;
    (view.role == Role::BarOfProgress
        && view.states.includes(State::VisibleInScreen)
        && !view.defunct())
    .then_some(object)
}

// Tell whether an event said that the object has another role, which nobody has asked yet.
fn role_in_doubt(mirror: &Mirror, object: ObjectId) -> bool {
    mirror
        .accessible_object(object)
        .is_some_and(|view| view.obsolete(option_flags::OBSOLETE_ROLE))
}

/// Verifies it belongs to the active application and stores its full address.
fn progress_source(mirror: &Mirror, object: ObjectId, active_bus: &str) -> Option<ObjectAddress> {
    let (sender, file_path) = mirror.reference(object)?;
    let source = ReferenceObject { sender, file_path };
    (sender == active_bus && visible_bar(mirror, source).is_some())
        .then(|| ObjectAddress::from_reference(source))
        .flatten()
}

#[cfg(test)]
#[path = "progress_bar/test_suite.rs"]
mod test_suite;
