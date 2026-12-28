//! Passive evdev read to cut speech and audio; off by default. It does not capture, reinject, log
//! or publish the observed codes.

use std::error::Error;
use std::fmt::{Display, Formatter};
use std::os::fd::{AsFd, BorrowedFd};

use application_layer::{CutSpeech, CutoffImmediate, ErrorCutoff};
use domain::PolicyCutoffKeyboard;
use ffi_linux::{DeviceInput, Errno, ErrorReadingInput, EventInputRaw, MAX_EVENTS_INPUT};

const MAX_CODE: u16 = 767;
const WORDS_CONTROL: usize = 12;

/// Explicit configuration; the default value contains no device.
#[derive(Clone, Debug, Default)]
pub struct ConfigurationCutoffPassive {
    active: Option<Options>,
}

#[derive(Clone, Debug)]
struct Options {
    item_index: u32,
    policy: PolicyCutoffKeyboard,
    controls: [u64; WORDS_CONTROL],
}

/// Failure of the explicit list, before any descriptor is opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorConfigurationCutoffPassive {
    CodeOutsideOfRange,
    CodeDuplicate,
    ControlWithoutCodes,
    ModifiersUnclassified,
}

impl Display for ErrorConfigurationCutoffPassive {
    fn fmt(&self, value_format: &mut Formatter<'_>) -> std::fmt::Result {
        write!(value_format, "entrada.corte_pasivo.configuracion: {self:?}")
    }
}
impl Error for ErrorConfigurationCutoffPassive {}

impl ConfigurationCutoffPassive {
    /// Validates unique evdev codes from 1 to 767, without inferring symbols or XKB.
    ///
    /// # Errors
    /// `SoloControl` requires a non-empty list; both policies reject codes out of range (including
    /// `KEY_RESERVED=0`) or duplicates. The policy that spares lone modifiers is rejected, since
    /// this reader is not told which codes they are. No descriptor is opened.
    pub fn activated(
        item_index: u32,
        policy: PolicyCutoffKeyboard,
        codes_control: &[u16],
    ) -> Result<Self, ErrorConfigurationCutoffPassive> {
        if policy == PolicyCutoffKeyboard::OnlyControl && codes_control.is_empty() {
            return Err(ErrorConfigurationCutoffPassive::ControlWithoutCodes);
        }
        if policy == PolicyCutoffKeyboard::AnyKeystrokeExceptModifiers {
            return Err(ErrorConfigurationCutoffPassive::ModifiersUnclassified);
        }
        let mut controls = [0_u64; WORDS_CONTROL];
        for &source_code in codes_control {
            if !(1..=MAX_CODE).contains(&source_code) {
                return Err(ErrorConfigurationCutoffPassive::CodeOutsideOfRange);
            }
            let item_index = usize::from(source_code);
            let bit = 1_u64 << (item_index % 64);
            if controls[item_index / 64] & bit != 0 {
                return Err(ErrorConfigurationCutoffPassive::CodeDuplicate);
            }
            controls[item_index / 64] |= bit;
        }
        Ok(Self {
            active: Some(Options {
                item_index,
                policy,
                controls,
            }),
        })
    }
}

/// A failed opening always closes any descriptor acquired.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorOpeningCutoffPassive {
    Platform(Errno),
    NoIsKeyboard,
}
impl Display for ErrorOpeningCutoffPassive {
    fn fmt(&self, value_format: &mut Formatter<'_>) -> std::fmt::Result {
        write!(value_format, "entrada.corte_pasivo.apertura: {self:?}")
    }
}
impl Error for ErrorOpeningCutoffPassive {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Platform(error) => Some(error),
            Self::NoIsKeyboard => None,
        }
    }
}

/// Terminal causes, without exposing the code, value or instant of any key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CauseEndPassive {
    ClosedItem,
    StreamLost,
    KeyInvalidates,
    Reading(ErrorReadingInput),
}

/// State of the single read of the turn, with no internal retries or waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateAttentionPassive {
    Dataset,
    WithoutData,
    Halted,
    Completed(CauseEndPassive),
}

/// Results in the order of each attempted cut, including all their errors.
///
/// A terminal keeps the earlier cuts of the same batch. The descriptor is already closed when it is
/// returned. It contains no keys or timestamps.
#[must_use]
#[derive(Debug)]
pub struct ReportCutoffPassive<V, A> {
    current_status: StateAttentionPassive,
    read_values: usize,
    processed_values: usize,
    cuts: usize,
    results: [Option<Result<(), ErrorCutoff<V, A>>>; MAX_EVENTS_INPUT],
}
impl<V, A> ReportCutoffPassive<V, A> {
    fn new_item(current_status: StateAttentionPassive) -> Self {
        Self {
            current_status,
            read_values: 0,
            processed_values: 0,
            cuts: 0,
            results: [const { None }; MAX_EVENTS_INPUT],
        }
    }
    #[must_use]
    pub const fn current_status(&self) -> StateAttentionPassive {
        self.current_status
    }
    /// Events delivered by read; it may include an unprocessed suffix after a terminal.
    #[must_use]
    pub const fn events_read(&self) -> usize {
        self.read_values
    }
    /// Valid events processed; excludes the terminal and its suffix.
    #[must_use]
    pub const fn events_processed(&self) -> usize {
        self.processed_values
    }
    #[must_use]
    pub const fn cuts(&self) -> usize {
        self.cuts
    }
    pub fn results(&self) -> impl Iterator<Item = &Result<(), ErrorCutoff<V, A>>> {
        self.results[..self.cuts].iter().filter_map(Option::as_ref)
    }
}

/// Reader of a passive RDONLY opening, with no thread and no exclusive capture.
pub struct ReaderPassiveCutoff {
    engine: Engine<DeviceInput>,
}
impl ReaderPassiveCutoff {
    /// Off returns `None` before opening any FD. On requires a full keyboard; it does not change
    /// the clock nor purge the events from the opening.
    ///
    /// # Errors
    /// Keeps the opening/capabilities error, or rejects another device.
    pub fn open_resource(
        configuration: ConfigurationCutoffPassive,
    ) -> Result<Option<Self>, ErrorOpeningCutoffPassive> {
        Self::open_with(configuration, DeviceInput::open_resource)
    }
    fn open_with(
        configuration: ConfigurationCutoffPassive,
        open_resource: impl FnOnce(u32) -> Result<DeviceInput, Errno>,
    ) -> Result<Option<Self>, ErrorOpeningCutoffPassive> {
        let Some(options) = configuration.active else {
            return Ok(None);
        };
        let input_entry =
            open_resource(options.item_index).map_err(ErrorOpeningCutoffPassive::Platform)?;
        if !input_entry.capabilities().is_keyboard() {
            return Err(ErrorOpeningCutoffPassive::NoIsKeyboard);
        }
        // Not changing the clock avoids purging events that arrived since the opening. The report
        // does not use or publish evdev timestamps.
        Ok(Some(Self {
            engine: Engine::new_item(input_entry, options),
        }))
    }
    #[must_use]
    pub fn descriptor(&self) -> Option<BorrowedFd<'_>> {
        self.engine.input_entry.as_ref().map(AsFd::as_fd)
    }
    /// Cierre idempotente; no sintetiza eventos ni modifica permisos.
    pub fn shut(&mut self) {
        self.engine.shut();
    }
    /// Makes at most one read of 64 events, without waiting or reserving internal memory. Each
    /// permitted press or repeat cuts audio and speech before the next event is examined. The
    /// borrowed controls must meet `CorteInmediato`. An opening in the middle of a sequence may see
    /// repeat/release without a prior press.
    pub fn manage<V: CutoffImmediate, A: CutoffImmediate>(
        &mut self,
        voice: &V,
        audio: &A,
    ) -> ReportCutoffPassive<V::Error, A::Error> {
        self.engine.manage(voice, audio)
    }
}

trait Input {
    fn read_from(&mut self, destination: &mut [EventInputRaw]) -> Result<usize, ErrorReadingInput>;
}
impl Input for DeviceInput {
    fn read_from(&mut self, destination: &mut [EventInputRaw]) -> Result<usize, ErrorReadingInput> {
        self.read_from(destination)
    }
}
struct Engine<E> {
    input_entry: Option<E>,
    options: Options,
}
impl<E: Input> Engine<E> {
    fn new_item(input_entry: E, options: Options) -> Self {
        Self {
            input_entry: Some(input_entry),
            options,
        }
    }
    fn shut(&mut self) {
        drop(self.input_entry.take());
    }
    fn complete<V, A>(
        &mut self,
        cause: CauseEndPassive,
        mut report: ReportCutoffPassive<V, A>,
    ) -> ReportCutoffPassive<V, A> {
        self.shut();
        report.current_status = StateAttentionPassive::Completed(cause);
        report
    }
    fn manage<V: CutoffImmediate, A: CutoffImmediate>(
        &mut self,
        voice: &V,
        audio: &A,
    ) -> ReportCutoffPassive<V::Error, A::Error> {
        let mut report = ReportCutoffPassive::new_item(StateAttentionPassive::Dataset);
        let mut events = [EventInputRaw::default(); MAX_EVENTS_INPUT];
        let read_values = match self.read_batch(&mut events) {
            Ok(quantity) => quantity,
            Err(StateAttentionPassive::Completed(cause)) => return self.complete(cause, report),
            Err(current_status) => return ReportCutoffPassive::new_item(current_status),
        };
        report.read_values = read_values;
        for &input_event in &events[..read_values] {
            let truncates = match classify(input_event, &self.options) {
                Ok(truncates) => truncates,
                Err(cause) => return self.complete(cause, report),
            };
            report.processed_values += 1;
            if truncates {
                // At most one cut per event: the prefix fits in the 64 positions.
                report.results[report.cuts] = Some(CutSpeech::with_controls(voice, audio));
                report.cuts += 1;
            }
        }
        report
    }
    fn read_batch(&mut self, events: &mut [EventInputRaw]) -> Result<usize, StateAttentionPassive> {
        let input_entry = self
            .input_entry
            .as_mut()
            .ok_or(StateAttentionPassive::Completed(
                CauseEndPassive::ClosedItem,
            ))?;
        match input_entry.read_from(events) {
            Ok(0) => Err(StateAttentionPassive::Completed(CauseEndPassive::Reading(
                ErrorReadingInput::End,
            ))),
            Ok(quantity) => Ok(quantity),
            Err(ErrorReadingInput::Platform(Errno::AGAIN)) => {
                Err(StateAttentionPassive::WithoutData)
            }
            Err(ErrorReadingInput::Platform(Errno::INTR)) => Err(StateAttentionPassive::Halted),
            Err(error) => Err(StateAttentionPassive::Completed(CauseEndPassive::Reading(
                error,
            ))),
        }
    }
}
fn classify(input_event: EventInputRaw, options: &Options) -> Result<bool, CauseEndPassive> {
    match (input_event.value_type, input_event.source_code) {
        (0, 3) => Err(CauseEndPassive::StreamLost),
        (1, 1..=MAX_CODE) => {
            if !(0..=2).contains(&input_event.input_value) {
                return Err(CauseEndPassive::KeyInvalidates);
            }
            let item_index = usize::from(input_event.source_code);
            let control = options.controls[item_index / 64] & (1_u64 << (item_index % 64)) != 0;
            Ok(options
                .policy
                .must_cut(input_event.input_value != 0, control))
        }
        (1, _) => Err(CauseEndPassive::KeyInvalidates),
        _ => Ok(false), // LED, REP, MSC, movimiento y demás no solicitan corte.
    }
}

#[cfg(test)]
mod test_suite;
