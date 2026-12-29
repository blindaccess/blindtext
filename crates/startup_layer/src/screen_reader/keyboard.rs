//! The keyboard of the reader: its cut, the service of the sessions that lack one, and its opening.

use std::env;
use std::sync::Arc;
use std::time::Instant;

use application_layer::marks::{Causes, Key, NoticeCutoff, RecordInRing};
use concurrency::Consumer;
use domain::{KeyboardLocks, ReaderKey};
use infrastructure_audio::ControlAudio;
use infrastructure_speech::ControlOfSpeech;
use infrastructure_wayland::{ErrorMonitorKeyboard, ErrorStartInput};
use reader_loop::surroundings::{KeyboardSource, KeyboardUnavailable, OpenedKeyboard};

use super::session_link::SESSION_BUS;

mod input_thread;
mod own_service;

pub(super) use input_thread::{ClientOfInput, PiecesCutoff, ThreadOfInput};
use input_thread::{Input, SLOTS_INPUT, start_reader};
use own_service::OwnKeyboard;
pub(super) use own_service::THREAD as OWN_THREAD;

/// What is needed to reopen the keyboard monitor when Orca releases the name (f08.002).
///
/// The pieces of the per-key cut are consumed when opening the monitor, so reopening builds a new
/// key ring and new marks off the fast path; the reader of those marks is discarded because they
/// are diagnostic only.
pub(super) struct Keyboard {
    control: ControlAudio,
    voice: ControlOfSpeech,
    data: DataKeyboard,
    desktop_updated: bool,
    own_service: Option<OwnKeyboard>,
}

/// What the keyboard needs before the voice and the audio exist.
pub(super) struct DataKeyboard {
    pub(super) notice: Arc<NoticeCutoff>,
    pub(super) base: Instant,
    pub(super) causes: Arc<Causes>,
    pub(super) key_button: ReaderKey,
}

/// How the first opening ended.
pub(super) enum FirstOpening {
    Opened(ThreadOfInput, ClientOfInput),
    /// Another reader, such as Orca, has the keyboard: there is no fight (f08.002).
    Taken,
    /// There is no session bus, so the reader goes on without its keys.
    WithoutSession,
    Failed,
}

impl Keyboard {
    /// Keeps what is needed to open the monitor.
    #[must_use]
    pub(super) fn new(control: &ControlAudio, voice: ControlOfSpeech, data: DataKeyboard) -> Self {
        Self {
            control: control.clone(),
            voice,
            data,
            desktop_updated: false,
            own_service: None,
        }
    }

    /// Opens the keyboard for the first time, with the marks of the startup.
    pub(super) fn open_first(&mut self, pieces: PiecesCutoff) -> FirstOpening {
        match self.start(pieces) {
            Ok(Some(Input { threadlet, client })) => FirstOpening::Opened(threadlet, client),
            Ok(None) => FirstOpening::WithoutSession,
            Err(KeyboardUnavailable::Taken) => FirstOpening::Taken,
            Err(KeyboardUnavailable::Unreadable) => FirstOpening::Failed,
        }
    }

    // Start the thread of the keyboard, or nothing without a session bus.
    fn start(&mut self, pieces: PiecesCutoff) -> Result<Option<Input>, KeyboardUnavailable> {
        let own_service = self.ensure_service();
        let (control, voice) = (self.control.clone(), self.voice.clone());
        let started = start_reader(control, voice, pieces, self.data.key_button, own_service);
        self.desktop_updated = matches!(&started, Err(error) if error.desktop_updated());
        started.map_err(|error| match error {
            ErrorStartInput::Monitor(ErrorMonitorKeyboard::Busy) => KeyboardUnavailable::Taken,
            _ => KeyboardUnavailable::Unreadable,
        })
    }

    // Start the own service if the compositor needs it and it is not running.
    fn ensure_service(&mut self) -> bool {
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

    // The pieces of a new opening, and where its keys come out.
    fn new_pieces(&self) -> Option<(PiecesCutoff, Consumer<Key>)> {
        let (keycaps, cuts) = concurrency::create_ring(SLOTS_INPUT).ok()?;
        // The marks of this opening are not reported: they are diagnostic and the startup ring has
        // already got its reader.
        let (output_writer, _reader) = concurrency::create_marks(SLOTS_INPUT).ok()?;
        let pieces = PiecesCutoff {
            notice: Arc::clone(&self.data.notice),
            output_writer: RecordInRing::new(output_writer),
            base: self.data.base,
            causes: Arc::clone(&self.data.causes),
            keycaps,
        };
        Some((pieces, cuts))
    }
}

impl KeyboardSource for Keyboard {
    fn open(&mut self) -> Result<OpenedKeyboard, KeyboardUnavailable> {
        let (pieces, cuts) = self.new_pieces().ok_or(KeyboardUnavailable::Unreadable)?;
        let started = self.start(pieces)?.ok_or(KeyboardUnavailable::Unreadable)?;
        let Input { threadlet, client } = started;
        Ok(OpenedKeyboard {
            reader: Box::new(client),
            worker: Box::new(threadlet),
            cuts,
        })
    }

    fn take_without_keyboard(&mut self, now: Instant) -> bool {
        let service = self.own_service.as_mut();
        service.is_some_and(|service| service.take_without_keyboard(now))
    }

    fn own_locks(&self) -> Option<KeyboardLocks> {
        self.own_service.as_ref().map(OwnKeyboard::locks)
    }

    fn is_desktop_updated(&self) -> bool {
        self.desktop_updated
    }
}
