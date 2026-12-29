//! What the reader asks of the keyboard while it runs.

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::Thread;

use application_layer::keyboard_port::{
    KeyCut, KeyReader, KeyboardEnded, KeyboardUnreachable, ReceivedKey,
};
use domain::{KEY_SAY_ALL, KeyEvent, OperatingMode};

use crate::input_cutoff::EventWithCutoff;
use crate::reader_grabs::KEYPAD_INSERT;
use crate::repetition::Repeater;
use crate::service::{ClientInput, Shared};

// Keep the underlying web mode while one key belongs to the application.
#[derive(Default)]
pub(in crate::service) struct CaptureRequests {
    pub(in crate::service) requested: AtomicBool,
    pub(in crate::service) active: AtomicBool,
    pub(in crate::service) bypass: AtomicBool,
    pub(in crate::service) ready: AtomicBool,
    /// The arrows with the reader key go through the cells of a table.
    pub(in crate::service) table_arrows: AtomicBool,
}

impl CaptureRequests {
    // Restore the current table after the first non-modifier press.
    pub(in crate::service) fn observe(&self, mode: OperatingMode, event: KeyEvent) {
        if mode == OperatingMode::PassThrough
            && event.pressed_key()
            && !crate::input_cutoff::is_modifier(event.symbol)
            && event.symbol != 0xFF63
            && event.symbol != KEYPAD_INSERT
        {
            self.ready.store(false, Ordering::Release);
            self.bypass.store(false, Ordering::Release);
        }
    }

    // Tell whether a key goes on while it is held. Only in a table the one of "say all" does.
    pub(in crate::service) fn repeats(&self, symbol: u32, alone: bool) -> bool {
        alone || symbol != KEY_SAY_ALL || self.table_arrows.load(Ordering::Acquire)
    }

    // Give temporary pass-through priority over web navigation.
    pub(in crate::service) fn mode(&self) -> OperatingMode {
        if self.bypass.load(Ordering::Acquire) {
            OperatingMode::PassThrough
        } else if self.requested.load(Ordering::Acquire) {
            OperatingMode::Navigation
        } else {
            OperatingMode::Focus
        }
    }
}

impl Shared {
    // Tell whether a held key that the reader repeats by itself goes on.
    pub(in crate::service) fn goes_on(&self, event: KeyEvent, repeater: &Repeater) -> bool {
        self.capture.repeats(event.symbol, repeater.is_alone())
    }

    // Wake the thread of the keyboard, which looks at what is asked of it.
    fn tell(&self) -> Result<(), KeyboardUnreachable> {
        Ok(self.notice_stop.wake().map_err(io::Error::from)?)
    }
}

impl<V, A> KeyReader for ClientInput<V, A> {
    fn next_key(&mut self) -> Result<Option<ReceivedKey>, KeyboardEnded> {
        match self.next_event() {
            Ok(event) => Ok(event.map(|event| received(&event))),
            Err(reason) => Err(KeyboardEnded { code: reason as u8 }),
        }
    }

    fn wake(&self, reader: Thread) {
        self.register_consumer(reader);
    }

    fn pass_next_key(&self) -> Result<(), KeyboardUnreachable> {
        self.shared_value
            .capture
            .bypass
            .store(true, Ordering::Release);
        self.shared_value.tell()
    }

    fn take_pass_confirmation(&self) -> bool {
        let ready = &self.shared_value.capture.ready;
        ready.load(Ordering::Acquire) && ready.swap(false, Ordering::AcqRel)
    }

    fn follow_table(&self, active: bool) {
        let arrows = &self.shared_value.capture.table_arrows;
        arrows.store(active, Ordering::Release);
    }

    fn request_web_navigation(&self, active: bool) -> Result<(), KeyboardUnreachable> {
        let requested = &self.shared_value.capture.requested;
        if requested.load(Ordering::Relaxed) == active {
            return Ok(());
        }
        requested.store(active, Ordering::Release);
        self.shared_value.tell()
    }

    fn web_navigation_active(&self) -> bool {
        self.shared_value.capture.active.load(Ordering::Acquire)
    }
}

// Leave out why a cut failed: the reader only needs to know that the voice goes on.
const fn received<V, A>(event: &EventWithCutoff<V, A>) -> ReceivedKey {
    ReceivedKey {
        key: event.input_event,
        captured_mode: event.captured_mode,
        cut: match event.result_cutoff {
            None => KeyCut::NotAsked,
            Some(Ok(())) => KeyCut::Done,
            Some(Err(_)) => KeyCut::Failed,
        },
        answered: event.answered,
    }
}
