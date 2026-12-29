//! Announces progress bars of the active application between voice commands.

use std::collections::VecDeque;
use std::error::Error;
use std::fmt::Write as _;
use std::time::{Duration, Instant};

use domain::{ClassAnnouncement, ObjectId, ProgressPercent, Role, State, TextFixed, say_if_cut};
use infrastructure_atspi::input_event::ReferenceObject;
use infrastructure_atspi::mirror::Mirror;
use infrastructure_atspi::mirror::table::option_flags;
use infrastructure_atspi::service::{
    BatchFocus, ProgressResponse, RequestProgress, StateBatchFocus,
};
use messages::progress_bar::{CAPACITY_LABEL, write_progress};
use messages::screen_reader::name_cut;
use messages::speak_focus::CAPACITY_PHRASE_FOCUS;

use super::super::{ReaderLoop, relations::Destination};
use super::unsaid::Scope;

const PROGRESS_INTERVAL: Duration = Duration::from_secs(10);
/// Least time between two phrases, whatever their bars.
const PHRASE_GAP: Duration = Duration::from_secs(2);
/// The wait for a question that does not fit among those in flight.
const PAUSE_WITHOUT_ROOM: Duration = Duration::from_millis(50);
const RECENT_BARS: usize = 16;

#[derive(Clone, Copy)]
struct ProgressAnnouncement {
    object: ObjectId,
    percent: ProgressPercent,
    time: Instant,
}

/// Keeps at most one request, and the bars that changed meanwhile.
pub(in super::super) struct ProgressBars {
    request: RequestProgress,
    /// The question about a bar that may have become something else.
    card: Box<BatchFocus>,
    pending: Option<Asked>,
    queued: Vec<ObjectId>,
    /// A question had no room, so the next one waits until then.
    ask_at: Option<Instant>,
    spoken: SpokenBars,
}

/// What was asked about a bar.
#[derive(Clone, Copy)]
enum Asked {
    Card(ObjectId),
    Value(ObjectId),
}

/// What was last said of each recent bar.
struct SpokenBars {
    recent: [Option<ProgressAnnouncement>; RECENT_BARS],
    /// The bars that ended too close to another phrase, to be asked again one by one.
    ended: VecDeque<ObjectId>,
}

impl ProgressBars {
    // Reserves memory when mounting the reader.
    pub(in super::super) fn new_item() -> Self {
        Self {
            request: RequestProgress::new_item(),
            card: Box::new(BatchFocus::new_item()),
            pending: None,
            queued: Vec::with_capacity(RECENT_BARS),
            ask_at: None,
            spoken: SpokenBars::new_item(),
        }
    }

    // Ask later for a bar that changed, once and within the reserved memory.
    fn enqueue(&mut self, object: ObjectId) {
        if self.queued.len() < RECENT_BARS && !self.queued.contains(&object) {
            self.queued.push(object);
        }
    }

    // Keep a bar whose question had no room. It may be its last change.
    fn ask_later(&mut self, object: ObjectId) {
        self.enqueue(object);
        self.ask_at = Some(Instant::now() + PAUSE_WITHOUT_ROOM);
    }

    // Take the next bar to ask, or the one whose end is still to be told.
    fn next_bar(&mut self, now: Instant) -> Option<ObjectId> {
        if self.ask_at.is_some_and(|when| now < when) {
            return None;
        }
        self.ask_at = None;
        if self.queued.is_empty() {
            self.spoken.ended_bar(now)
        } else {
            Some(self.queued.remove(0))
        }
    }
}

impl SpokenBars {
    fn new_item() -> Self {
        Self {
            recent: [None; RECENT_BARS],
            ended: VecDeque::with_capacity(RECENT_BARS),
        }
    }

    // Decide if an update is said, and remember it if so.
    fn record(&mut self, update: ProgressAnnouncement) -> bool {
        let mut same = self.recent.iter().flatten();
        let last = same.find(|last| last.object == update.object);
        if last.is_some_and(|last| !should_announce(*last, update)) {
            return false;
        }
        if self.is_close(update.time) {
            if update.percent.value() == 100
                && self.ended.len() < RECENT_BARS
                && !self.ended.contains(&update.object)
            {
                self.ended.push_back(update.object);
            }
            return false;
        }
        self.remember(update);
        true
    }

    // The phrase had no place, not even to wait. The end is told later, and any other value has another one
    // after it.
    fn put_off(&mut self, object: ObjectId, percent: ProgressPercent) {
        for slot in &mut self.recent {
            slot.take_if(|last| last.object == object);
        }
        if percent.value() == 100 && self.ended.len() < RECENT_BARS && !self.ended.contains(&object)
        {
            self.ended.push_back(object);
        }
    }

    // Tell if another progress phrase was said just before.
    fn is_close(&self, now: Instant) -> bool {
        let phrases = self.recent.iter().flatten();
        phrases
            .map(|last| last.time)
            .max()
            .is_some_and(|last| now.duration_since(last) < PHRASE_GAP)
    }

    // Replace the same bar, a free place or the bar said longest ago.
    fn remember(&mut self, update: ProgressAnnouncement) {
        let slot = self.recent.iter_mut().min_by_key(|slot| match slot {
            Some(last) if last.object == update.object => (0, None),
            None => (1, None),
            Some(last) => (2, Some(last.time)),
        });
        if let Some(slot) = slot {
            *slot = Some(update);
        }
    }

    // Take a bar whose end was put off, once its phrase no longer comes close to another.
    fn ended_bar(&mut self, now: Instant) -> Option<ObjectId> {
        if self.is_close(now) {
            return None;
        }
        self.ended.pop_front()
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
                self.announcement.progress.enqueue(object);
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
            && let Some(object) = progress.next_bar(Instant::now())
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
        let source = destination.reference();
        if role_in_doubt(mirror, object) {
            let sent =
                service.send_patient_focus(&mut progress.card, source.sender, source.file_path);
            progress.pending = sent.is_ok().then_some(Asked::Card(object));
        } else {
            let sent = service.start_progress(&mut progress.request, source);
            progress.pending = sent.is_ok().then_some(Asked::Value(object));
        }
        if progress.pending.is_none() {
            progress.ask_later(object);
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
            progress.enqueue(object);
            return Ok(());
        }
        if progress.spoken.record(ProgressAnnouncement {
            object,
            percent,
            time: Instant::now(),
        }) && !self.speak_progress(object, percent)?
        {
            self.announcement.progress.spoken.put_off(object, percent);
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
        let mut name = TextFixed::<CAPACITY_LABEL>::new_item();
        let view = self.live.service_ref().mirror().accessible_object(object);
        let known = view.and_then(|view| view.as_domain().object_name);
        let _ = name.write_str(known.unwrap_or_default());
        say_if_cut(&mut name, name_cut(self.voice.language()));
        let mut text = TextFixed::<CAPACITY_PHRASE_FOCUS>::new_item();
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
        progress.queued.clear();
        progress.spoken.recent.fill(None);
        progress.spoken.ended.clear();
    }
}

/// Validates the bar's role and state before querying the value.
fn visible_bar(mirror: &Mirror, source: ReferenceObject<'_>) -> Option<ObjectId> {
    let object = mirror.id_de(source.sender, source.file_path)?;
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
fn progress_source(mirror: &Mirror, object: ObjectId, active_bus: &str) -> Option<Destination> {
    let (sender, file_path) = mirror.reference(object)?;
    let source = ReferenceObject { sender, file_path };
    (sender == active_bus && visible_bar(mirror, source).is_some())
        .then(|| Destination::desde(source))
        .flatten()
}

/// The end is told at once. Any other change waits, also the restart of a finished bar.
fn should_announce(previous: ProgressAnnouncement, update: ProgressAnnouncement) -> bool {
    let from = previous.percent.value();
    let to = update.percent.value();
    from != to && (to == 100 || update.time.duration_since(previous.time) >= PROGRESS_INTERVAL)
}

#[cfg(test)]
#[path = "progress_bar/test_suite.rs"]
mod test_suite;
