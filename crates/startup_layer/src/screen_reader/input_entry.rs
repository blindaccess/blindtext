//! The `hablar-foco` input thread: it cuts the voice from right there, without going through the
//! core's loop.
//!
//! The passive service of `infraestructura_wayland` claims the keyboard monitor, and as the first
//! handling of each key it calls the immediate cut: first the audio, then the voice. This module's
//! audio adapter raises the generation and writes the cut marks (key arrival and generation raised)
//! into its own ring; the audio callback marks in another ring the first frame that no longer
//! delivers the cut phrase. The loop learns of it later, when it drains the input client, so as not
//! to resume the cut phrase.
//!
//! The key path takes no locks and reserves no memory: the adapter keeps the mark writer in a
//! single-thread `RefCell`, and everything that crosses threads was built before launching.

#![allow(clippy::result_large_err)] // conserva el error completo del servicio, sin empaquetarlo.

use std::cell::RefCell;
use std::env;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use application_layer::CutoffImmediate;
use application_layer::RecordLatency;

use super::origin_state::{Causes, Key};
use super::registration::RecordInRing;
use concurrency::{MarkGeneration, MarkSlot, Producer};
use domain::{PolicyCutoffKeyboard, ReaderKey};
use infrastructure_audio::{ControlAudio, ErrorStreamAudio};
use infrastructure_speech::{ControlOfSpeech, ErrorControlSpeech};
use infrastructure_wayland::modifiers::{
    ErrorModifiersVirtual, PreparationModifiersReader, ProfileKeyboard, prepare_modifiers_reader,
};
use infrastructure_wayland::reader_grabs::ReaderGrabs;
use infrastructure_wayland::repetition::ConfigurationRepetition;
use infrastructure_wayland::{
    ClientInput, ConfigurationMonitor, ConfigurationServiceInput, ErrorStartInput, ThreadInput,
    start_service_input_with_repetition, start_service_input_with_shortcuts_exact,
};

use super::cut_stages::StageCutoff;
use super::echo_stages::StageEcho;
use super::own_keyboard::OwnKeyboard;

/// The keyboard profile that corresponds to the chosen reader key (decision 0064). It is the same
/// mapping for the monitor captures and for the loop's tracking.
#[must_use]
pub(crate) const fn profile_of(key_button: ReaderKey) -> ProfileKeyboard {
    match key_button {
        ReaderKey::Insert => ProfileKeyboard::Desktop,
        ReaderKey::LockUppercase => ProfileKeyboard::Laptop,
        ReaderKey::BothFeminine => ProfileKeyboard::BothMasculine,
    }
}

/// Prepares the reader key tracking according to the preference.
///
/// The numeric keypad's Insert always accompanies Insert, but it is captured as a standalone key
/// and never as a modifier of the composer (decision 0111).
pub(crate) fn prepare_key_of_reader(
    key_button: ReaderKey,
) -> Result<PreparationModifiersReader, ErrorModifiersVirtual> {
    prepare_modifiers_reader(
        profile_of(key_button),
        key_button != ReaderKey::LockUppercase,
        &[],
    )
}

/// How long to wait for the keyboard monitor to accept the connection.
const TIMEOUT_OPENING: std::time::Duration = std::time::Duration::from_secs(2);
const SESSION_BUS: &str = "DBUS_SESSION_BUS_ADDRESS";
/// Keys waiting in the output ring before the loop drains them.
const SLOTS_INPUT: usize = 256;
/// The input client with its concrete errors.
pub type ClientOfInput = ClientInput<ErrorControlSpeech, ErrorStreamAudio>;
/// The already-cut event published by the input service.
pub type EventOfInput =
    infrastructure_wayland::EventWithCutoff<ErrorControlSpeech, ErrorStreamAudio>;
/// The input thread with its concrete controls.
pub type ThreadOfInput = ThreadInput<ControlOfSpeech, ControlCutoffAudio>;

/// The pending cut, so the callback can mark its first frame.
#[derive(Default)]
pub struct NoticeCutoff {
    pending: AtomicU32,
    /// The generation that the cut has raised.
    raised: MarkSlot,
}

impl NoticeCutoff {
    /// The notice shared between the input thread and the callback.
    #[must_use]
    pub fn new_item() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// The input thread has cut with this cause, and raised this generation.
    fn announce(&self, cause: u32, generation: MarkGeneration) {
        self.raised.put(generation);
        self.pending.store(cause, Ordering::Release);
    }

    /// The pending cut, once the callback has reached its generation.
    #[must_use]
    pub fn reached_by(&self, generation: MarkGeneration) -> Option<u32> {
        let cause = self.pending.load(Ordering::Acquire);
        (cause != 0 && self.raised.is_reached_by(generation)).then_some(cause)
    }

    /// The callback has marked this cut. One that was announced meanwhile still waits.
    pub fn settle(&self, cause: u32) {
        let _ = self
            .pending
            .compare_exchange(cause, 0, Ordering::AcqRel, Ordering::Relaxed);
    }
}

/// The pieces the control builds and that travel to the input thread.
pub struct PiecesCutoff {
    pub notice: Arc<NoticeCutoff>,
    /// Arrival and generation marks, for the input thread's exclusive use.
    pub output_writer: RecordInRing,
    /// zero time of all the run's marks.
    pub base: Instant,
    /// the cause generator, shared with the loop.
    pub causes: Arc<Causes>,
    /// Where the input thread notes each key that cuts, so the loop can tie to it what it causes.
    pub keycaps: Producer<Key>,
}

/// The audio flow control with the per-key cut marks.
pub struct ControlCutoffAudio {
    control: ControlAudio,
    marks: RefCell<RecordInRing>,
    notice: Arc<NoticeCutoff>,
    base: Instant,
    causes: Arc<Causes>,
    keycaps: RefCell<Producer<Key>>,
}

impl ControlCutoffAudio {
    /// Wraps the flow control and adds the cut marks to it.
    #[must_use]
    pub fn new_item(control: ControlAudio, pieces: PiecesCutoff) -> Self {
        Self {
            control,
            marks: RefCell::new(pieces.output_writer),
            notice: pieces.notice,
            base: pieces.base,
            causes: pieces.causes,
            keycaps: RefCell::new(pieces.keycaps),
        }
    }

    /// Nanoseconds since the zero hour.
    fn nanos(&self) -> u64 {
        u64::try_from(self.base.elapsed().as_nanos()).unwrap_or(u64::MAX)
    }

    /// Notes the key for the loop before cutting, so that each cut from the input thread, including
    /// the one that fails, has its place in the ring and the order matches that of the events. If
    /// the ring is full or the loop is already gone, it notes nothing: the loop gives it another
    /// cause.
    fn note_key(&self, key_button: Key) {
        if let Ok(mut keycaps) = self.keycaps.try_borrow_mut() {
            let _ = keycaps.transmit_message(key_button);
        }
    }

    /// Writes a cut mark; if the writer were borrowed, it discards it.
    fn stamp(&self, stage: u8, cause: u32, nanos: u64) {
        if let Ok(mut marks) = self.marks.try_borrow_mut() {
            marks.stamp(stage, cause, nanos);
        }
    }
}

impl CutoffImmediate for ControlCutoffAudio {
    type Error = ErrorStreamAudio;

    /// Raises the audio generation and marks the arrival and the end of the cut. The input thread
    /// calls it as the first handling of the key; it takes no locks and reserves nothing.
    fn cut_off(&self) -> Result<(), Self::Error> {
        let arrival = self.nanos();
        let cause = self.causes.following();
        self.note_key(Key {
            cause,
            arrival_ns: arrival,
            answered: false,
        });
        let raised = self.control.cut_off()?;
        self.notice.announce(cause, raised.generation());
        let increase = self.nanos();
        self.stamp(StageCutoff::KeyArrival.number(), cause, arrival);
        self.stamp(StageCutoff::GenerationIncrease.number(), cause, increase);
        // The same arrival, for the character echo section.
        self.stamp(StageEcho::KeyArrival.number(), cause, arrival);
        Ok(())
    }

    // The application can answer a key before its notice reaches the reader.
    fn keep_answer(&self) -> bool {
        let arrival_ns = self.nanos();
        if !self.causes.take_answer(arrival_ns) {
            return false;
        }
        self.note_key(Key {
            cause: self.causes.following(),
            arrival_ns,
            answered: true,
        });
        true
    }
}

/// What starting the service returns: the thread to close it and the client to drain it.
pub struct Input {
    pub threadlet: ThreadOfInput,
    pub client: ClientOfInput,
}

/// What is needed to reopen the keyboard monitor when Orca releases the name (f08.002).
///
/// The pieces of the per-key cut are consumed when opening the monitor, so reopening builds a new
/// key ring and new marks off the fast path; the reader of those marks is discarded because they
/// are diagnostic only.
pub struct Keyboard {
    pub(super) control: ControlAudio,
    pub(super) voice: ControlOfSpeech,
    pub(super) notice: Arc<NoticeCutoff>,
    pub(super) base: Instant,
    pub(super) causes: Arc<Causes>,
    pub(super) key_button: ReaderKey,
    pub(super) desktop_updated: bool,
    own_service: Option<OwnKeyboard>,
}

impl Keyboard {
    /// Keeps what is needed to reopen the monitor.
    #[must_use]
    pub(crate) fn new_item(
        control: &ControlAudio,
        voice: &ControlOfSpeech,
        project_data: &super::assembly::DataKeyboard,
    ) -> Self {
        Self {
            control: control.clone(),
            voice: voice.clone(),
            notice: Arc::clone(&project_data.notice),
            base: project_data.base,
            causes: Arc::clone(&project_data.causes),
            key_button: project_data.key_button,
            desktop_updated: false,
            own_service: None,
        }
    }

    /// Starts the own service if the compositor needs it and it is not running.
    pub(super) fn ensure_service(&mut self) -> bool {
        if !self
            .own_service
            .as_ref()
            .is_some_and(OwnKeyboard::is_running)
        {
            self.own_service = env::var(SESSION_BUS)
                .ok()
                .and_then(|address| OwnKeyboard::start(&address));
        }
        self.own_service.is_some()
    }

    /// Tells once that the own service has no keyboard to read.
    pub(super) fn take_without_keyboard(&mut self, now: Instant) -> bool {
        let service = self.own_service.as_mut();
        service.is_some_and(|service| service.take_without_keyboard(now))
    }

    /// The locks of the own service, while it runs.
    pub(super) fn own_locks(&self) -> Option<domain::KeyboardLocks> {
        self.own_service.as_ref().map(OwnKeyboard::locks)
    }

    /// Opens the monitor and the input thread, with new pieces.
    ///
    /// # Errors
    /// The monitor is missing or its name is held by another reader.
    pub fn open_resource(
        &mut self,
    ) -> Result<Option<(Input, concurrency::Consumer<Key>)>, ErrorStartInput> {
        let own_service = self.ensure_service();
        let (keycaps, consumer) = concurrency::create_ring(SLOTS_INPUT)?;
        // The marks of this opening are not reported: they are diagnostic and the startup ring has
        // already got its reader.
        let (output_writer, _reader) = concurrency::create_marks(SLOTS_INPUT)?;
        let pieces = PiecesCutoff {
            notice: Arc::clone(&self.notice),
            output_writer: RecordInRing::new_item(output_writer),
            base: self.base,
            causes: Arc::clone(&self.causes),
            keycaps,
        };
        let input_entry = start_reader(
            self.control.clone(),
            self.voice.clone(),
            pieces,
            self.key_button,
            own_service,
        );
        self.desktop_updated = matches!(&input_entry, Err(error) if error.desktop_updated());
        let input_entry = input_entry?;
        Ok(input_entry.map(|input_entry| (input_entry, consumer)))
    }
}

/// Starts the input thread if there is a session bus with the keyboard monitor. Without a bus it is
/// not a command error: `hablar-foco` still has no per-key cut and counts it.
///
/// # Errors
/// The monitor is missing, does not accept the name, or a service resource is missing.
pub fn start_reader(
    control: ControlAudio,
    voice: ControlOfSpeech,
    pieces: PiecesCutoff,
    key_reader: ReaderKey,
    own_service: bool,
) -> Result<Option<Input>, ErrorStartInput> {
    let Some(direction_value) = env::var(SESSION_BUS).ok() else {
        return Ok(None);
    };
    let audio = ControlCutoffAudio::new_item(control, pieces);
    let configuration = ConfigurationServiceInput {
        direction_value: &direction_value,
        monitor: ConfigurationMonitor {
            own_service,
            ..ConfigurationMonitor::default()
        },
        capacity_output: SLOTS_INPUT,
        policy_cutoff: PolicyCutoffKeyboard::AnyKeystrokeExceptModifiers,
        limit_opening: Instant::now() + TIMEOUT_OPENING,
    };
    let preparation = prepare_key_of_reader(key_reader)
        .map_err(|_| ErrorStartInput::Platform(std::io::Error::other("atajos")))?;
    let grabs = ReaderGrabs::from_symbols(preparation.symbols_captured());
    // The composer already captures the chord while the reader key is held.
    let desktops = env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let (threadlet, client) = if desktops.split(':').any(|desktop| desktop == "KDE") {
        start_service_input_with_repetition(
            configuration,
            &grabs.modifiers,
            &grabs.keystrokes,
            repetition(&repeated_keys(domain::MASK_READER), &repeated_keys(0)),
            voice,
            audio,
        )?
    } else {
        start_service_input_with_shortcuts_exact(
            configuration,
            &grabs.modifiers,
            &grabs.keystrokes,
            voice,
            audio,
        )?
    };
    Ok(Some(Input { threadlet, client }))
}

// Go on with these keys, with the reader key or without it, while they are held.
const fn repetition<'a>(keycaps: &'a [u32], alone: &'a [u32]) -> ConfigurationRepetition<'a> {
    ConfigurationRepetition {
        wait_delay: Duration::from_millis(500),
        interval: Duration::from_millis(40),
        keycaps,
        alone,
    }
}

// The keys of the commands that go on while they are held, with the reader key or without it.
fn repeated_keys(mask: u32) -> Vec<u32> {
    let mut symbols: Vec<u32> = domain::SHORTCUTS_READER
        .iter()
        .filter(|shortcut| {
            // the service only lets the second one go on in a table
            let goes_on = shortcut.reader_command.accepts_repetition()
                || shortcut.symbol == domain::KEY_SAY_ALL;
            shortcut.mask == mask && goes_on
        })
        .map(|shortcut| shortcut.symbol)
        .collect();
    symbols.sort_unstable();
    symbols.dedup();
    symbols
}

#[cfg(test)]
mod test_suite {
    use super::{ReaderGrabs, prepare_key_of_reader};
    use domain::ReaderKey;

    const INSERT: u32 = 0xFF63;
    const INSERT_NUMERIC: u32 = 0xFF9E;
    const LOCK_UPPERCASE: u32 = 0xFFE5;

    #[test]
    fn keypad_insert_follows_insert_and_is_never_a_grabbed_modifier() {
        for key_button in ReaderKey::ALL_FEMININE {
            let preparation = prepare_key_of_reader(key_button).expect("prepara");
            let symbols = preparation.symbols_captured();
            assert_eq!(
                symbols.contains(&INSERT_NUMERIC),
                key_button != ReaderKey::LockUppercase,
                "{key_button:?}"
            );
            let grabs = ReaderGrabs::from_symbols(symbols);
            assert!(!grabs.modifiers.contains(&INSERT_NUMERIC), "{key_button:?}");
        }
        for key_button in [ReaderKey::Insert, ReaderKey::BothFeminine] {
            let preparation = prepare_key_of_reader(key_button).expect("prepara");
            assert!(
                preparation.symbols_captured().contains(&INSERT),
                "{key_button:?}"
            );
        }
    }

    #[test]
    fn caps_lock_alone_does_not_capture_keypad_insert() {
        let preparation = prepare_key_of_reader(ReaderKey::LockUppercase).expect("prepara");
        let symbols = preparation.symbols_captured();
        assert!(symbols.contains(&LOCK_UPPERCASE));
        assert!(!symbols.contains(&INSERT_NUMERIC));
        assert!(!symbols.contains(&INSERT));
    }
}
