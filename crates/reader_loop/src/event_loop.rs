//! the reader's core loop: a single thread alternating accessibility bus events with pieces of
//! synthesis.
//!
//! on each turn it checks whether a termination signal arrived, applies the pending events, and if
//! any of them is a focus change it cuts what is being said and sends the new phrase; then it
//! advances the pending focus batch and passes a piece of voice to the audio. when there is nothing
//! to do it sleeps on a single waiting point (`park_timeout`, inside `Live::wait_until_ready`) and polls
//! nothing: it is woken by a bus event, a batch result, the espeak worker when it publishes pcm,
//! and the pipewire callback when it frees space in the audio ring while the loop was waiting for
//! it. the wait time is that of the next real deadline: the bus reconnection attempt, the close
//! and, as a cap, `LIMIT_WAIT`, which bounds the check of signals and of the audio state. with a
//! configured spin (f11.029, `lazo/espera.rs`) it spins for a short while before sleeping, but only
//! if there has been recent activity. the focus path uses no `Mutex`, writes no logs and reuses the
//! buffers reserved at startup.
//!
//! two times: the name and role come out as soon as focus arrives, since the mirror already knows
//! them; the batch that asks for state, position and description goes without waiting, and its
//! result is said next if the focus is still current. the last focus wins: each new focus cuts the
//! voice, cancels the previous batch and discards its second time.

use crate::LoopError;
use messages::language::SessionLanguage;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::applications::Batch;
pub(super) use application_layer::pending_phrase::CAPACITY_TEXT;
use application_layer::{
    ReaderHost,
    awaited_sound::AwaitedSound,
    keyboard_port::KeyReader,
    marks::{Causes, Key, Marker, NoticeFrame},
    pending_phrase::PendingPhrase,
    queries::ApplicationLink,
    voice_port::VoiceOutput,
};
use concurrency::{Consumer, PolicyWait};
use domain::{MAXIMUM_ANCESTORS, ObjectId, TextFixed};

mod announcement_memory;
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
mod focus_details;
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
mod source_items;
mod spoken_text;
mod startup_notices;
mod states;
mod terminal;
#[cfg(test)]
mod test_events;
mod text_cursor;
mod text_preferences;
mod value_copy;
mod wait_period;
mod wake;
mod writing;
pub use coexistence::Coexistence;
pub use counters::{Counters, ShutdownEvent};
pub use hits::SourceName;
pub use text_preferences::TextPreferences;
use wait_period::WaitLoop;
pub use wake::SamplesWake;

use super::journal::Log;
use super::origin_state::Origin;
use crate::Live;

/// how long to wait for the last phrase to finish once `--events` is fulfilled.
const TIMEOUT_SHUTDOWN: Duration = Duration::from_secs(5);
/// bytes of the bus name and of the path of the focused object. a unique bus name takes a few bytes
/// (`:1.123`), and an accessibility path is around 40 (`/org/a11y/atspi/accessible/` plus a
/// number); 256 leaves ample margin without reserving. if either does not fit, the focus is
/// discarded.
const CAPACITY_REFERENCE: usize = 256;
/// padding of the fixed ancestor array: the length says how many slots are valid.
const WITHOUT_ANCESTOR: ObjectId = match ObjectId::new(1) {
    Some(id) => id,
    None => panic!("uno es un identificador válido"),
};

/// the loop with everything it reserved at startup.
// each boolean is a single-use state of the same loop (waits and pending marks)
#[allow(clippy::struct_excessive_bools)]
pub struct ReaderLoop {
    live: Live,
    /// what is asked of the computer.
    host: &'static dyn ReaderHost,
    pub voice: Box<dyn VoiceOutput>,
    /// The language of what the reader says by itself.
    language: SessionLanguage,
    indicator: Marker,
    /// the cause waiting for its first frame in the audio callback.
    frame_state: Arc<NoticeFrame>,
    verification_batch: Batch,
    journal: Log,
    phrase: TextFixed<CAPACITY_TEXT>,
    value_copy: value_copy::Duplicate,
    /// What each source of announcements remembers.
    announcement: announcement_memory::AnnouncementMemory,
    /// the session's desktop environment, read once at startup (decision 0070). the coexistence
    /// with Orca in the keyboard monitor, if the session bus could be watched.
    coexistence: Option<coexistence::Coexistence>,
    bus: TextFixed<CAPACITY_REFERENCE>,
    file_path: TextFixed<CAPACITY_REFERENCE>,
    /// where the causes come from: the shared generator and the keys that originate them.
    origin_state: Origin,
    /// the orders whose first sound has not been written.
    awaited: AwaitedSound,
    counters: Counters,
    /// the questions about the details of a focus.
    details: focus_details::FocusDetails,
    /// the text of the current cause that the engine has not yet accepted; `phrase` keeps it.
    retry: PendingPhrase,
    /// the input thread's client, if available.
    keyboard: Option<Box<dyn KeyReader>>,
    /// the test pause still to be made; it is consumed when made (f08.050).
    pause_pending: Option<Duration>,
    /// what the user writes, and what is said of it.
    writing: writing::Writing,
    /// the wait policy and the idle streak.
    wait_period: WaitLoop,
    /// how long the loop took to take each focus since the bus published it.
    wakeups: SamplesWake,
    /// the window that is prepared before its focus (f06.035, f18.028).
    prewarm: prewarmed::Prewarm,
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
    /// the accumulated reservations of the focus in progress and whether one is being measured;
    /// only with `count-reservations` (f11.031).
    #[cfg(feature = "count-reservations")]
    reservations: (usize, bool),
}

impl ReaderLoop {
    /// reserves the loop's buffers all at once.
    #[must_use]
    pub fn new(
        (live, host): (Live, &'static dyn ReaderHost),
        (voice, language): (Box<dyn VoiceOutput>, SessionLanguage),
        marker: Marker,
        frame: Arc<NoticeFrame>,
    ) -> Self {
        Self {
            live,
            host,
            voice,
            language,
            indicator: marker,
            frame_state: frame,
            verification_batch: Batch::default(),
            journal: Log::without_text(),
            phrase: TextFixed::new(),
            value_copy: value_copy::new(),
            announcement: announcement_memory::AnnouncementMemory::new(),
            coexistence: None,
            bus: TextFixed::new(),
            file_path: TextFixed::new(),
            origin_state: Origin::new(),
            awaited: AwaitedSound::starting(Instant::now()),
            counters: Counters::default(),
            details: focus_details::FocusDetails::default(),
            retry: PendingPhrase::default(),
            keyboard: None,
            pause_pending: None,
            writing: writing::Writing::new(),
            wait_period: WaitLoop::new(PolicyWait::WITHOUT_ROTATION),
            wakeups: SamplesWake::new(),
            prewarm: prewarmed::Prewarm::default(),
            pane: None,
            minimized_window: minimized_window::MinimizedWindow::default(),
            spoken_text: text_cursor::TextCursor::new(),
            commands: commands::CommandState::new(),
            notice_text: Arc::new(NoticeFrame::default()),
            #[cfg(feature = "count-reservations")]
            reservations: (0, false),
        }
    }

    /// Select the speech journal before handling the first focus event.
    #[must_use]
    pub fn with_journal(mut self, journal: Log) -> Self {
        self.journal = journal;
        self
    }

    /// the wait policy: by default it sleeps directly, without spinning.
    #[must_use]
    pub const fn with_wait(mut self, policy: PolicyWait) -> Self {
        self.wait_period = WaitLoop::new(policy);
        self
    }

    /// the input thread's client, if it could be opened; counts whether the attempt failed.
    /// registers this thread as a consumer so that each published frame wakes it from its wait,
    /// which is what makes the key echo immediate.
    #[must_use]
    pub fn with_input(
        mut self,
        keyboard: Option<Box<dyn KeyReader>>,
        unsuccessful_attempt: bool,
    ) -> Self {
        self.counters.input_failed = u32::from(unsuccessful_attempt);
        if let Some(keyboard) = &keyboard {
            keyboard.wake(std::thread::current());
        }
        self.keyboard = keyboard;
        self
    }

    /// the cause generator shared with the input thread and the ring where it records each cutting
    /// key: whatever a key causes carries its cause.
    #[must_use]
    pub fn with_source(mut self, causes: Arc<Causes>, keycaps: Consumer<Key>) -> Self {
        self.origin_state = Origin::new().with_keys(causes, keycaps);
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
        self.prewarm.is_disabled = !enabled;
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
            session: self.coexistence.take().and_then(Coexistence::into_session),
        }
    }

    /// applies the batch of events to the mirror and handles the last focus change it carries. says
    /// whether there was a focus to handle; a focus whose reference did not fit in its buffer is
    /// discarded and counted, and the round goes on as if it had not arrived.
    fn handle_events(&mut self) -> Result<bool, LoopError> {
        if self.live.populate(&mut self.verification_batch) == 0 {
            return Ok(false);
        }
        let delivered_value = self.indicator.now_ns();
        self.live.apply(&mut self.verification_batch);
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
            return self.meet_unreadable_focus();
        }
        // the batch is already filtered: the focus's cause is assigned inside `speak`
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
