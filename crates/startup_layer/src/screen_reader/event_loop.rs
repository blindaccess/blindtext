//! the reader's core loop: a single thread alternating accessibility bus events with pieces of
//! synthesis.
//!
//! on each turn it checks whether a termination signal arrived, applies the pending events, and if
//! any of them is a focus change it cuts what is being said and sends the new phrase; then it
//! advances the pending focus batch and passes a piece of voice to the audio. when there is nothing
//! to do it sleeps on a single waiting point (`park_timeout`, inside `Vivo::esperar`) and polls
//! nothing: it is woken by a bus event, a batch result, the espeak worker when it publishes pcm,
//! and the pipewire callback when it frees space in the audio ring while the loop was waiting for
//! it. the wait time is that of the next real deadline: the bus reconnection attempt, the close
//! and, as a cap, `TOPE_ESPERA`, which bounds the check of signals and of the audio state. with a
//! configured spin (f11.029, `lazo/espera.rs`) it spins for a short while before sleeping, but only
//! if there has been recent activity. the focus path uses no `Mutex`, writes no logs and reuses the
//! buffers reserved at startup.
//!
//! two times: the name and role come out as soon as focus arrives, since the mirror already knows
//! them; the batch that asks for state, position and description goes without waiting, and its
//! result is said next if the focus is still current. the last focus wins: each new focus cuts the
//! voice, cancels the previous batch and discards its second time.

use std::error::Error;
use std::sync::Arc;
use std::time::{Duration, Instant};

use concurrency::{Consumer, PolicyWait};
use domain::{EchoMode, MAXIMUM_ANCESTORS, ObjectId, TextFixed};
use infrastructure_atspi::batch_events::BatchEvents;
use infrastructure_atspi::service::BatchFocus;
use infrastructure_atspi::service::sort_batch;

mod audio;
mod audit;
mod batch;
mod case;
mod character_attributes;
mod coexistence;
mod commands;
mod confirmed_echo;
mod continuous_reading;
mod counters;
mod cut_text;
mod descendant;
mod displaced_focus;
mod document_load;
mod focus_recheck;
mod gecko;
mod hits;
mod hyperlink;
mod initial_focus;
mod input_entry;
mod input_value;
mod inverse_label;
mod lock_keys;
mod logical_level;
mod minimized_window;
mod navigation_target;
mod overview;
mod pane;
mod prewarmed;
mod properties;
mod property_table;
mod reading_place;
mod refused_answer;
mod related_context;
mod relations;
mod rescue_focus;
mod reservations;
mod reverberation;
mod revision_edit;
// Drive the reader loop until the session changes.
mod application_sleep;
mod run;
mod selection_text;
mod shortcuts;
mod source_items;
mod spoken_text;
mod startup_notices;
mod states;
mod terminal;
#[cfg(test)]
mod test_events;
mod text_cursor;
mod value_copy;
mod wait_period;
mod wake;
use batch::PendingBatch;
pub(crate) use coexistence::Coexistence;
pub use counters::{Counters, ShutdownEvent};
pub use hits::SourceName;
use wait_period::WaitLoop;
pub(crate) use wake::SamplesWake;

use super::frame_state::NoticeFrame;
use super::input_entry::ClientOfInput;
use super::journal::Log;
use super::origin_state::{Causes, Key, Origin};
pub(super) use super::retry::CAPACITY_TEXT;
use super::retry::Retry;
use super::speech_output::SpeechOutput;
use super::stages::Marker;
use super::two_times::TwoTimes;
use crate::diagnostics::bus::Live;

/// how long to wait for the last phrase to finish once `--eventos` is fulfilled.
const TIMEOUT_SHUTDOWN: Duration = Duration::from_secs(5);
/// bytes of the bus name and of the path of the focused object. a unique bus name takes a few bytes
/// (`:1.123`), and an accessibility path is around 40 (`/org/a11y/atspi/accessible/` plus a
/// number); 256 leaves ample margin without reserving. if either does not fit, the focus is
/// discarded.
const CAPACITY_REFERENCE: usize = 256;
/// bytes of the bus and path copied from a window activation to prewarm. they are the same
/// reference texts as the focus; the copy avoids touching the batch when it has already been freed.
const CAPACITY_PREWARMED: usize = 256;
/// padding of the fixed ancestor array: the length says how many slots are valid.
const WITHOUT_ANCESTOR: ObjectId = match ObjectId::new_item(1) {
    Some(id) => id,
    None => panic!("uno es un identificador válido"),
};

/// the loop with everything it reserved at startup.
// each boolean is a single-use state of the same loop (waits and pending marks)
#[allow(clippy::struct_excessive_bools)]
pub struct ReaderLoop {
    live: Live,
    pub(super) voice: SpeechOutput,
    indicator: Marker,
    /// the cause waiting for its first frame in the audio callback.
    frame_state: Arc<NoticeFrame>,
    verification_batch: BatchEvents,
    journal: Log,
    phrase: TextFixed<CAPACITY_TEXT>,
    value_copy: value_copy::Duplicate,
    /// the ancestor chain of the previous focus, from root to parent: what was already said
    /// (f11.009).
    ancestors_previous: [ObjectId; MAXIMUM_ANCESTORS],
    ancestors_previous_long: usize,
    /// the chain of the current focus, built without reserving.
    ancestors_current: [ObjectId; MAXIMUM_ANCESTORS],
    ancestors_current_long: usize,
    /// the last focus announcement and the state of the windows that may leave it stale.
    announcement: pane::AnnouncementMemory,
    /// the session's desktop environment, read once at startup (decision 0070). the coexistence
    /// with Orca in the keyboard monitor, if the session bus could be watched.
    coexistence: Option<coexistence::Coexistence>,
    bus: TextFixed<CAPACITY_REFERENCE>,
    file_path: TextFixed<CAPACITY_REFERENCE>,
    /// where the causes come from: the shared generator and the keys that originate them.
    origin_state: Origin,
    waiting_pcm: Option<u32>,
    /// the cause whose continuation is already in the engine and has not yet written its first pcm.
    /// The cause of a continuation and its order, until it sounds.
    waiting_continuation: Option<(u32, u64)>,
    /// the voice has already delivered the next order: the ring still has to accept a sample.
    continuation_per_mark: bool,
    /// since the last order there was a turn with the audio ring out of room.
    wait_place: bool,
    last_order: Instant,
    counters: Counters,
    /// which focus leads and which second time it waits for.
    two_times: TwoTimes,
    /// the focus batch in progress and what has to be remembered to say its second time.
    batch: Option<PendingBatch>,
    /// the last closed batch, with its storage, to reuse it for the next focus.
    batch_free: Option<BatchFocus>,
    /// the text of the current cause that the engine has not yet accepted; `frase` keeps it.
    retry: Retry,
    /// the input thread's client, if available.
    input_entry: Option<ClientOfInput>,
    /// the test pause still to be made; it is consumed when made (f08.050).
    pause_pending: Option<Duration>,
    /// character echo mode.
    reverberation: EchoMode,
    /// the notice of the echo's first audible frame.
    notice_echo: Arc<NoticeFrame>,
    confirmed_echo: confirmed_echo::EchoConfirmed,
    revision_edit: revision_edit::EditionText,
    /// the wait policy and the idle streak.
    wait_period: WaitLoop,
    /// how long the loop took to take each focus since the bus published it.
    wakeups: SamplesWake,
    /// the prewarm of the activated or created window, if there is one (f06.035, f18.028).
    prewarmed: Option<BatchFocus>,
    /// the activated window waiting for its deadline to speak on its own, if no focus arrives
    /// (f11.008).
    pane: Option<pane::PendingWindow>,
    minimized_window: minimized_window::MinimizedWindow,
    /// the cursor text state (f11.012).
    spoken_text: text_cursor::TextCursor,
    /// the state of the reader's commands (f11.015 to f11.017).
    commands: commands::CommandState,
    /// the notice of the cursor text's first audible frame.
    notice_text: Arc<NoticeFrame>,
    /// `--sin-precalentado` turns it off to compare.
    prewarmed_enabled: bool,
    /// the last windows of the batch that may prewarm the mirror.
    windows_for_preheat: prewarmed::WindowsForPreheat,
    /// the prewarm counts and the focus in progress, to compare with and without prewarm.
    count_value: prewarmed::CountFocuses,
    /// the accumulated reservations of the focus in progress and whether one is being measured;
    /// only with `contar-reservas` (f11.031).
    #[cfg(feature = "contar-reservas")]
    reservations: (usize, bool),
}

impl ReaderLoop {
    /// reserves the loop's buffers all at once.
    #[must_use]
    pub fn new(live: Live, voice: SpeechOutput, marker: Marker, frame: Arc<NoticeFrame>) -> Self {
        Self {
            live,
            voice,
            indicator: marker,
            frame_state: frame,
            verification_batch: BatchEvents::new_instance(),
            journal: Log::without_text(),
            phrase: TextFixed::new_item(),
            value_copy: value_copy::new_instance(),
            ancestors_previous: [WITHOUT_ANCESTOR; MAXIMUM_ANCESTORS],
            ancestors_previous_long: 0,
            ancestors_current: [WITHOUT_ANCESTOR; MAXIMUM_ANCESTORS],
            ancestors_current_long: 0,
            announcement: pane::AnnouncementMemory::new_instance(),
            coexistence: None,
            bus: TextFixed::new_item(),
            file_path: TextFixed::new_item(),
            origin_state: Origin::new_item(),
            waiting_pcm: None,
            waiting_continuation: None,
            continuation_per_mark: false,
            wait_place: false,
            last_order: Instant::now(),
            counters: Counters::default(),
            two_times: TwoTimes::new_item(),
            batch: None,
            batch_free: None,
            retry: Retry::new_item(),
            input_entry: None,
            pause_pending: None,
            reverberation: EchoMode::No,
            notice_echo: Arc::new(NoticeFrame::default()),
            confirmed_echo: confirmed_echo::EchoConfirmed::new_item(),
            revision_edit: revision_edit::EditionText::new_instance(),
            wait_period: WaitLoop::new_instance(PolicyWait::WITHOUT_ROTATION),
            wakeups: SamplesWake::new_items(),
            prewarmed: None,
            pane: None,
            minimized_window: minimized_window::MinimizedWindow::default(),
            spoken_text: text_cursor::TextCursor::new_item(),
            commands: commands::CommandState::new_item(),
            notice_text: Arc::new(NoticeFrame::default()),
            prewarmed_enabled: true,
            windows_for_preheat: prewarmed::WindowsForPreheat::default(),
            count_value: prewarmed::CountFocuses::default(),
            #[cfg(feature = "contar-reservas")]
            reservations: (0, false),
        }
    }

    // Select the speech journal before handling the first focus event.
    #[must_use]
    pub(super) fn with_journal(mut self, journal: Log) -> Self {
        self.journal = journal;
        self
    }

    /// the wait policy: by default it sleeps directly, without spinning.
    #[must_use]
    pub const fn with_wait(mut self, policy: PolicyWait) -> Self {
        self.wait_period = WaitLoop::new_instance(policy);
        self
    }

    /// the input thread's client, if it could be opened; counts whether the attempt failed.
    /// registers this thread as a consumer so that each published frame wakes it from its wait,
    /// which is what makes the key echo immediate.
    #[must_use]
    pub fn with_input(mut self, client: Option<ClientOfInput>, unsuccessful_attempt: bool) -> Self {
        self.counters.input_failed = u32::from(unsuccessful_attempt);
        if let Some(client) = &client {
            client.register_consumer(std::thread::current());
        }
        self.input_entry = client;
        self
    }

    /// the cause generator shared with the input thread and the ring where it records each cutting
    /// key: whatever a key causes carries its cause.
    #[must_use]
    pub fn with_source(mut self, causes: Arc<Causes>, keycaps: Consumer<Key>) -> Self {
        self.origin_state = Origin::new_item().with_keys(causes, keycaps);
        self
    }

    /// the notice where the callback marks the cursor text's first audible frame.
    #[must_use]
    pub fn with_notice_text(mut self, notice: Arc<NoticeFrame>) -> Self {
        self.voice.watch_first_sound(Arc::clone(&notice));
        self.notice_text = notice;
        self
    }

    /// enables or disables the mirror prewarm when a window is activated (f06.035).
    #[must_use]
    pub const fn with_prewarmed(mut self, enabled: bool) -> Self {
        self.prewarmed_enabled = enabled;
        self
    }

    /// makes the loop sleep these milliseconds once, after the first phrase. useful to prove that
    /// the key cut does not depend on the kernel (f08.050).
    #[must_use]
    pub fn with_stop_core(mut self, milliseconds: Option<u64>) -> Self {
        self.pause_pending = milliseconds.map(Duration::from_millis);
        self
    }

    /// ends the loop and returns what has to be closed and counted.
    #[must_use]
    pub fn shut(mut self) -> ShutdownEvent {
        self.close_measurement_focus();
        self.note_hours_speech();
        (
            self.counters.blocks_speech,
            self.counters.blocks_speech_in_zero,
        ) = self.voice.blocks_of_speech();
        self.close_source_items();
        self.close_count_focus();
        ShutdownEvent {
            live: self.live,
            voice: self.voice,
            journal: self.journal,
            counters: self.counters,
            wakeups: self.wakeups,
            session_watch: self.coexistence.take().and_then(Coexistence::into_watcher),
        }
    }

    /// applies the batch of events to the mirror and handles the last focus change it carries. says
    /// whether there was a focus to handle; a focus whose reference did not fit in its buffer is
    /// discarded and counted, and the round goes on as if it had not arrived.
    fn handle_events(&mut self) -> Result<bool, Box<dyn Error>> {
        if self.live.populate(&mut self.verification_batch) == 0 {
            return Ok(false);
        }
        let delivered_value = self.indicator.now_ns();
        let service = self.live.service();
        sort_batch(service, &mut self.verification_batch, |_| {});
        self.handle_audit_changes();
        self.note_windows_for_preheat();
        self.note_minimized_window();
        self.note_change_of_window();
        self.note_window_activated();
        self.save_echo_of_the_batch();
        let (changes, received_bus, cropped) = self.save_last_focus();
        self.handle_rescue_of_focus(delivered_value, changes > 0);
        let opening = self.announcement.overview.take_opening();
        if changes == 0 {
            if let Some(opening) = opening {
                self.announce_view_general(delivered_value, opening)?;
                return Ok(true);
            }
            self.handle_cursor_of_the_batch()?;
            self.handle_states_of_the_batch(delivered_value)?;
            self.manage_the_focus_changes(delivered_value, None);
            return Ok(false);
        }
        self.counters.replaced = self
            .counters
            .replaced
            .saturating_add(changes.saturating_sub(1));
        if cropped {
            // without the full bus name or path it cannot search the mirror
            self.counters.references_recortadas += 1;
            return Ok(false);
        }
        // the batch is already filtered: the focus's cause is assigned inside `hablar`
        let filtered = self.indicator.now_ns();
        self.speak(delivered_value, filtered, received_bus)?;
        self.manage_the_focus_changes(delivered_value, received_bus);
        // a cursor of the new focus in the same batch is also handled
        self.handle_cursor_of_the_batch()?;
        Ok(true)
    }

    fn manage_the_focus_changes(&mut self, delivered_value: u64, focus_from: Option<Instant>) {
        self.handle_changes_token();
        self.handle_changes_table();
        self.handle_value_of_the_batch(delivered_value);
        self.handle_links_of_the_batch(focus_from);
        self.prepare_terminal_batch(focus_from);
    }
}
