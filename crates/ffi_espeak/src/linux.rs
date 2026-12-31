mod api;
mod catalog;
mod faults;
mod health_pcm;
mod parameters;
mod phonemes;
mod preparation;
mod recovery;
mod selection;

use api::Api;
pub use api::separates_clauses;
pub use catalog::{
    AgeSpeechEspeak, CatalogVoicesEspeak, CodeErrorCatalogVoices, ErrorCatalogVoices,
    FieldCatalogVoices, GenderSpeechEspeak, LanguageSpeechEspeak, MatchLanguageEspeak,
    PriorityLanguageEspeak, SpeechEspeak,
};
use faults::inspect_state;
use parameters::{ParameterEspeak, SETTINGS_INITIAL};
pub use parameters::{
    ParametersCurrentEspeak, SettingEspeak, query_parameters, query_parameters_preparation,
};
pub use phonemes::ClauseEspeak;
pub use preparation::{InitialVoice, LabelEspeak};

use std::any::Any;
use std::cell::Cell;
use std::ffi::{CStr, c_int, c_short, c_void};
use std::marker::PhantomData;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;
use std::rc::Rc;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

pub use faults::{ErrorEspeak, ErrorHealthPcmEspeak};
pub use selection::{ErrorIdentitySpeechEspeak, ErrorSelectionSpeechEspeak};

const _: () = assert!(std::mem::size_of::<c_short>() == std::mem::size_of::<i16>());
const STOPPED: c_int = 0x1000_0eff;
const ENCODING_UNKNOWN: c_int = 0x1000_10ff;
static CLAIMED: AtomicBool = AtomicBool::new(false);
static API: OnceLock<Api> = OnceLock::new();
#[cfg(test)]
thread_local! { static FAILURE_OUTPUT: Cell<c_int> = const { Cell::new(0) }; }

struct State {
    api: &'static Api,
    /// The length of each piece of audio, which a recovery asks for again.
    chunk_ms: c_int,
    frequency: u32,
    ready_for_close: bool,
    voice: selection::SpeechRestore,
}
impl Drop for State {
    fn drop(&mut self) {
        // a partial initialization has no demonstrated cleanup: the c resources and the library are
        // kept until exit, without releasing the cycle.
        if self.ready_for_close {
            // SAFETY: the exclusive owner no longer runs synthesis; the library remains loaded.
            unsafe {
                (self.api.callback)(None);
                (self.api.complete)();
            }
        }
    }
}
/// early preparation, transferable only once to the voice thread.
pub struct PreparationEspeak {
    current_status: State,
    catalog: catalog::StateCatalog,
}
/// engine limited to the thread that adopts it.
///
/// ```
/// fn needs_nothing<T>() {}
/// needs_nothing::<ffi_espeak::EngineEspeak>();
/// ```
/// ```compile_fail,E0277
/// fn needs_send<T: Send>() {}
/// needs_send::<ffi_espeak::EngineEspeak>();
/// ```
/// ```compile_fail,E0277
/// fn needs_sync<T: Sync>() {}
/// needs_sync::<ffi_espeak::EngineEspeak>();
/// ```
pub struct EngineEspeak {
    current_status: State,
    confirmed_values: [SettingEspeak; 3],
    _thread: PhantomData<Rc<()>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResultSynthesis {
    Finished,
    CancelledItem,
    StoppedPerReceiver,
}

impl EngineEspeak {
    // Both paths build the engine with the same confirmed configuration.
    fn from_state(current_status: State) -> Self {
        Self {
            current_status,
            confirmed_values: SETTINGS_INITIAL,
            _thread: PhantomData,
        }
    }

    #[must_use]
    pub fn frequency(&self) -> u32 {
        self.current_status.frequency
    }
    /// # Errors
    /// returns an error if the speed is outside 80 to 450 or espeak fails.
    pub fn speed(&mut self, input_value: i32) -> Result<(), ErrorEspeak> {
        self.apply_setting(SettingEspeak::speed(input_value)?)
    }
    /// # Errors
    /// returns an error if the pitch is outside 0 to 100 or espeak fails.
    pub fn tone(&mut self, input_value: i32) -> Result<(), ErrorEspeak> {
        self.apply_setting(SettingEspeak::tone(input_value)?)
    }
    /// # Errors
    /// returns an error if the volume is outside 0 to 200 or espeak fails.
    pub fn volume(&mut self, input_value: i32) -> Result<(), ErrorEspeak> {
        self.apply_setting(SettingEspeak::volume(input_value)?)
    }
    /// applies an already validated adjustment, between syntheses and on the thread that owns the
    /// engine.
    /// # Errors
    /// keeps the state returned by espeak for the requested operation.
    pub fn apply_setting(&mut self, setting: SettingEspeak) -> Result<(), ErrorEspeak> {
        let (object_name, parameter, _, _) = setting.parameter.limits();
        // SAFETY: exclusive engine, call between synthesis and validated adjustment of private
        // fields.
        inspect_state(object_name, unsafe {
            (self.current_status.api.parameter)(parameter, setting.input_value, 0)
        })?;
        let item_index = match setting.parameter {
            ParameterEspeak::Speed => 0,
            ParameterEspeak::Tone => 1,
            ParameterEspeak::Volume => 2,
        };
        self.confirmed_values[item_index] = setting;
        Ok(())
    }

    /// the receiver processes the borrowed block during the call; `false` requests a stop.
    /// `cancel` is checked on each callback; it does not guarantee maximum cut latency.
    ///
    /// # Errors
    /// returns espeak errors, reentry, invalid samples or receiver panic.
    pub fn synthesize(
        &mut self,
        spoken_text: &CStr,
        receiver: impl FnMut(&[i16]) -> bool,
        cancel: &AtomicBool,
    ) -> Result<ResultSynthesis, ErrorEspeak> {
        let api = self.current_status.api;
        self.synthesize_with("sintetizar", receiver, cancel, || {
            // SAFETY: synchronous mode, text and context live until return; no retention or
            // reentry.
            unsafe {
                (api.synthesize)(
                    spoken_text.as_ptr().cast(),
                    spoken_text.to_bytes_with_nul().len(),
                    0,
                    1,
                    0,
                    1,
                    ptr::null_mut(),
                    ptr::null_mut(),
                )
            }
        })
    }

    /// synthesizes a key name through the specific espeak api. uses the current voice; does not
    /// translate all symbols nor resolve a keyboard map. the receiver and cancellation keep the
    /// contract of `synthesize`. does not promise to restore ssml parameters nor admits other
    /// library users.
    /// # Errors
    /// rejects an empty name or invalid utf8; keeps c errors of synthesis or cancellation, reentry,
    /// invalid samples and receiver panic.
    pub fn synthesize_key(
        &mut self,
        object_name: &CStr,
        receiver: impl FnMut(&[i16]) -> bool,
        cancel: &AtomicBool,
    ) -> Result<ResultSynthesis, ErrorEspeak> {
        if object_name.to_bytes().is_empty() || object_name.to_str().is_err() {
            return Err(ErrorEspeak::NameKeyInvalid);
        }
        let api = self.current_status.api;
        self.synthesize_with("sintetizar_tecla", receiver, cancel, || {
            // SAFETY: configured synchronous output; name and context live until returning from c.
            unsafe { (api.key_button)(object_name.as_ptr()) }
        })
    }

    /// Synthesizes a scalar with the current voice and the same contract as `synthesize`. The
    /// availability and the spoken name depend on the library and its data.
    ///
    /// # Errors
    /// Returns `CharacterNoAvailable` if the symbol is missing, in addition to the synthesis
    /// errors.
    pub fn synthesize_character(
        &mut self,
        character: char,
        receiver: impl FnMut(&[i16]) -> bool,
        cancel: &AtomicBool,
    ) -> Result<ResultSynthesis, ErrorEspeak> {
        let function = self
            .current_status
            .api
            .character
            .ok_or(ErrorEspeak::CharacterNoAvailable)?;
        // The Rust scalar reaches at most 0x10ffff and fits in Linux wchar_t.
        #[allow(clippy::cast_possible_wrap)]
        let input_value = u32::from(character) as libc::wchar_t;
        self.synthesize_with("sintetizar_caracter", receiver, cancel, || {
            // SAFETY: synchronous output and valid context until the C return.
            unsafe { function(input_value) }
        })
    }

    #[cfg(test)]
    fn parameters_current(&self) -> Result<[SettingEspeak; 3], ErrorEspeak> {
        let read_from = |parameter: ParameterEspeak| {
            let (_, identifier, _, _) = parameter.limits();
            // SAFETY: getter of the same library, owner thread, and no synthesis or callback
            // active.
            let input_value = unsafe { (self.current_status.api.parameter_current)(identifier, 1) };
            SettingEspeak::new(parameter, input_value)
        };
        Ok([
            read_from(ParameterEspeak::Speed)?,
            read_from(ParameterEspeak::Tone)?,
            read_from(ParameterEspeak::Volume)?,
        ])
    }

    fn synthesize_with(
        &mut self,
        operation: &'static str,
        mut receiver: impl FnMut(&[i16]) -> bool,
        cancel: &AtomicBool,
        execute: impl FnOnce() -> c_int,
    ) -> Result<ResultSynthesis, ErrorEspeak> {
        if CONTEXT.with(|c| !c.get().is_null()) {
            return Err(ErrorEspeak::Reentry);
        }
        let mut context = Context {
            receiver: &mut receiver,
            cancel,
            cause: None,
            crash: None,
        };
        let guard = Guard::install_project(&mut context);
        let current_status = execute();
        drop(guard);
        if current_status == STOPPED || context.cause.is_some() {
            // SAFETY: the synthesis has already returned and the same owner restores the espeak
            // state.
            inspect_state("cancelar", unsafe { (self.current_status.api.cancel)() })?;
        }
        // restore before destroying the payload: its destructor can also fail. both operations
        // occur after returning from the c boundary.
        drop(context.crash.take());
        conclude(operation, current_status, context.cause)
    }
}

/// How a synthesis ended. A failure of the library counts more than the cause of a stop.
fn conclude(
    operation: &'static str,
    current_status: c_int,
    cause: Option<Cause>,
) -> Result<ResultSynthesis, ErrorEspeak> {
    if current_status != STOPPED {
        inspect_state(operation, current_status)?;
    }
    match cause {
        Some(cause) => cause.outcome(),
        None if current_status == STOPPED => Err(ErrorEspeak::StoppingUnexpected),
        None => Ok(ResultSynthesis::Finished),
    }
}

#[derive(Clone, Copy)]
enum Cause {
    CancelledItem,
    Recipient,
    Invalidates,
    Panic,
}
impl Cause {
    /// How a synthesis that this cause stopped ends.
    const fn outcome(self) -> Result<ResultSynthesis, ErrorEspeak> {
        match self {
            Self::CancelledItem => Ok(ResultSynthesis::CancelledItem),
            Self::Recipient => Ok(ResultSynthesis::StoppedPerReceiver),
            Self::Invalidates => Err(ErrorEspeak::SamplesInvalid),
            Self::Panic => Err(ErrorEspeak::PanicReceiver),
        }
    }
}

struct Context<'a> {
    receiver: &'a mut dyn FnMut(&[i16]) -> bool,
    cancel: &'a AtomicBool,
    cause: Option<Cause>,
    crash: Option<Box<dyn Any + Send>>,
}
impl Context<'_> {
    /// Gives one block to the receiver. Fails with why the synthesis has to stop.
    ///
    /// # Safety
    /// `samples` is null or points to `quantity` samples that nobody changes during the call.
    unsafe fn take_block(&mut self, samples: *mut c_short, quantity: c_int) -> Result<(), Cause> {
        if let Some(cause) = self.cause {
            return Err(cause);
        }
        if self.cancel.load(Ordering::Acquire) {
            return Err(Cause::CancelledItem);
        }
        let length = usize::try_from(quantity).map_err(|_| Cause::Invalidates)?;
        if length == 0 {
            return Ok(());
        }
        if samples.is_null()
            || !samples.is_aligned()
            || length > isize::MAX as usize / std::mem::size_of::<i16>()
        {
            return Err(Cause::Invalidates);
        }
        // SAFETY: the pointer is aligned and not null, its length was validated, and the caller
        // promises that the block lives during the call.
        let block_segment = unsafe { std::slice::from_raw_parts(samples.cast::<i16>(), length) };
        if (self.receiver)(block_segment) {
            Ok(())
        } else {
            Err(Cause::Recipient)
        }
    }
}

thread_local! { static CONTEXT: Cell<*mut ()> = const { Cell::new(ptr::null_mut()) }; }
struct Guard;
impl Guard {
    fn install_project(context: &mut Context<'_>) -> Self {
        CONTEXT.with(|c| c.set(ptr::from_mut(context).cast()));
        Self
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        CONTEXT.with(|c| c.set(ptr::null_mut()));
    }
}

unsafe extern "C" fn callback(
    samples: *mut c_short,
    quantity: c_int,
    _events: *mut c_void,
) -> c_int {
    CONTEXT.with(|grid_cell| {
        let pointer = grid_cell.get();
        if pointer.is_null() {
            return 1;
        }
        // SAFETY: tls points to the exclusive context during this call, which is not reentrant.
        let context = unsafe { &mut *pointer.cast::<Context<'_>>() };
        // SAFETY: the block is the one of this call of the callback, and it is valid until it returns.
        let outcome = catch_unwind(AssertUnwindSafe(|| unsafe {
            context.take_block(samples, quantity)
        }));
        match outcome {
            Ok(Ok(())) => 0,
            Ok(Err(cause)) => {
                context.cause = Some(cause);
                1
            }
            Err(payload) => {
                context.crash = Some(payload);
                context.cause = Some(Cause::Panic);
                1
            }
        }
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::*;

    #[test]
    fn classification_restores_only_known_states() {
        for current_status in [-1, 123, 0x1000_02ff] {
            let error = ErrorEspeak::State {
                operation: "sintetizar",
                current_status,
            };
            assert!(!error.is_of_request());
            assert!(!error.allows_restore());
        }
        assert!(
            ErrorEspeak::State {
                operation: "sintetizar",
                current_status: 0x1000_04ff
            }
            .allows_restore()
        );
        assert!(
            ErrorEspeak::State {
                operation: "sintetizar",
                current_status: ENCODING_UNKNOWN
            }
            .is_of_request()
        );
        assert!(
            ErrorEspeak::State {
                operation: "tono",
                current_status: 22
            }
            .allows_restore()
        );
    }

    #[test]
    fn settings_validate_limits_without_initializing_c() {
        for (parameter, minimum, greatest) in [
            (ParameterEspeak::Speed, 80, 450),
            (ParameterEspeak::Tone, 0, 100),
            (ParameterEspeak::Volume, 0, 200),
        ] {
            assert!(SettingEspeak::new(parameter, minimum).is_ok());
            assert!(SettingEspeak::new(parameter, greatest).is_ok());
            for input_value in [minimum - 1, greatest + 1] {
                assert!(matches!(
                    SettingEspeak::new(parameter, input_value),
                    Err(ErrorEspeak::Parameter { input_value: declined, .. }) if declined == input_value
                ));
            }
        }
    }

    // a single real cycle: requires the library and es-419 data installed on linux.
    #[test]
    fn real_speech_cycle_covers_parameters_and_cancellation() {
        let preparation = PreparationEspeak::new().unwrap();
        assert!(matches!(
            PreparationEspeak::new(),
            Err(ErrorEspeak::CycleClaimed)
        ));
        std::thread::spawn(move || {
            let mut engine = preparation.adopt();
            check_first_key(&mut engine);
            let cancel = AtomicBool::new(false);
            check_speech_and_stops(&mut engine, &cancel);
            #[cfg(panic = "unwind")]
            check_receivers_that_fail(&mut engine, &cancel);
            check_voice(&mut engine, c"se puede hablar otra vez", &cancel);
            check_keys(&mut engine, &cancel);
            check_phonemes(&mut engine, &cancel);
            recovery::test_suite::check_volume_zero(&mut engine, &cancel);
            check_restoration(&mut engine, &cancel);
            drop(engine);
        })
        .join()
        .unwrap();
        assert!(matches!(
            PreparationEspeak::new(),
            Err(ErrorEspeak::CycleClaimed)
        ));
    }
    fn check_speech_and_stops(engine: &mut EngineEspeak, cancel: &AtomicBool) {
        assert!(engine.frequency() > 0);
        assert!(engine.speed(79).is_err());
        assert!(engine.tone(101).is_err());
        assert!(engine.volume(201).is_err());
        let mut summed_total = 0_u128;
        let mut quantity = 0_usize;
        assert_eq!(
            engine
                .synthesize(
                    c"hola, esta es una prueba de voz",
                    |samples| {
                        for &demonstration in samples {
                            summed_total +=
                                u128::from(i32::from(demonstration).unsigned_abs()).pow(2);
                            quantity += 1;
                        }
                        true
                    },
                    cancel
                )
                .unwrap(),
            ResultSynthesis::Finished
        );
        assert!(quantity > 0 && summed_total > 0);
        cancel.store(true, Ordering::Release);
        assert_eq!(
            engine
                .synthesize(c"cancelar esta frase", |_| true, cancel)
                .unwrap(),
            ResultSynthesis::CancelledItem
        );
        cancel.store(false, Ordering::Release);
        assert_eq!(
            engine
                .synthesize(c"detener esta frase", |_| false, cancel)
                .unwrap(),
            ResultSynthesis::StoppedPerReceiver
        );
    }

    #[cfg(panic = "unwind")]
    fn check_receivers_that_fail(engine: &mut EngineEspeak, cancel: &AtomicBool) {
        struct PayloadThatFails;
        impl Drop for PayloadThatFails {
            fn drop(&mut self) {
                panic!("fallo del destructor del payload");
            }
        }

        assert!(matches!(
            engine.synthesize(c"un receptor que falla", |_| panic!("prueba"), cancel),
            Err(ErrorEspeak::PanicReceiver)
        ));
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            engine.synthesize(
                c"payload con destructor que falla",
                |_| std::panic::panic_any(PayloadThatFails),
                cancel,
            )
        }));
        assert!(outcome.is_err());
    }

    fn check_restoration(engine: &mut EngineEspeak, cancel: &AtomicBool) {
        // injection into the private c executor and real repair of the same engine.
        let error = engine
            .synthesize_with("sintetizar", |_| true, cancel, || 0x1000_04ff)
            .unwrap_err();
        assert!(error.allows_restore());
        engine.restore_output().unwrap();
        FAILURE_OUTPUT.with(|failure| failure.set(12));
        assert!(matches!(
            engine.restore_output(),
            Err(ErrorEspeak::State {
                operation: "restablecer.salida",
                current_status: 12
            })
        ));
        // The rehearsal is at the end of the cycle: a partial engine is not reused.
    }

    fn check_refused_texts(engine: &mut EngineEspeak, destination: &mut [u8]) {
        assert_eq!(engine.phonemize(c"", &mut [], || true).unwrap(), 0);
        assert!(matches!(
            engine.phonemize(c"hola", &mut [], || true),
            Err(ErrorEspeak::DestinationPhonemesInsufficient)
        ));
        assert!(matches!(
            engine.phonemize(c"hola", destination, || false),
            Err(ErrorEspeak::PhonemizationCancelled)
        ));
        assert!(matches!(
            engine.phonemize(c"\xff", destination, || true),
            Err(ErrorEspeak::TextPhonemesInvalid)
        ));
        let long_form = std::ffi::CString::new(vec![b'a'; 4097]).unwrap();
        assert!(matches!(
            engine.phonemize(&long_form, destination, || true),
            Err(ErrorEspeak::TextPhonemesInvalid)
        ));
    }

    fn check_phonemes(engine: &mut EngineEspeak, cancel: &AtomicBool) {
        let preceding = engine.parameters_current().unwrap();
        let mut destination = [0; 16_384];
        let lexical_item = engine
            .phonemize(c"hola", &mut destination, || true)
            .unwrap();
        assert!(lexical_item > 0);
        let phonemes_word = destination[..lexical_item].to_vec();
        let phrase = engine
            .phonemize(c"hola, mundo. otra oración.", &mut destination, || true)
            .unwrap();
        assert!(phrase > lexical_item);
        assert!(std::str::from_utf8(&destination[..phrase]).is_ok());
        check_refused_texts(engine, &mut destination);
        let repeated_instance = engine
            .phonemize(c"hola", &mut destination, || true)
            .unwrap();
        assert_eq!(&destination[..repeated_instance], phonemes_word);
        assert_eq!(engine.parameters_current().unwrap(), preceding);
        let mut samples = 0;
        assert_eq!(
            engine
                .synthesize(
                    c"voz posterior a los fonemas",
                    |block_segment| {
                        samples += block_segment.len();
                        true
                    },
                    cancel
                )
                .unwrap(),
            ResultSynthesis::Finished
        );
        assert!(samples > 0);
    }

    fn check_first_key(engine: &mut EngineEspeak) {
        let preceding = engine.parameters_current().unwrap();
        let cancel = AtomicBool::new(true);
        assert_eq!(
            engine.synthesize_key(c"a", |_| true, &cancel).unwrap(),
            ResultSynthesis::CancelledItem
        );
        assert_eq!(engine.parameters_current().unwrap(), preceding);
        for object_name in [c"", c"\xff"] {
            assert!(matches!(
                engine.synthesize_key(object_name, |_| true, &cancel),
                Err(ErrorEspeak::NameKeyInvalid)
            ));
        }
    }

    fn check_keys(engine: &mut EngineEspeak, cancel: &AtomicBool) {
        let mut samples = 0_usize;
        assert_eq!(
            engine
                .synthesize_key(
                    c"a",
                    |block_segment| {
                        samples += block_segment.len();
                        true
                    },
                    cancel
                )
                .unwrap(),
            ResultSynthesis::Finished
        );
        assert!(samples > 0);
        engine.speed(200).unwrap();
        engine.tone(65).unwrap();
        engine.volume(80).unwrap();
        let adjusted = engine.parameters_current().unwrap();
        cancel.store(true, Ordering::Release);
        assert_eq!(
            engine.synthesize_key(c"a", |_| true, cancel).unwrap(),
            ResultSynthesis::CancelledItem
        );
        assert_eq!(engine.parameters_current().unwrap(), adjusted);
        cancel.store(false, Ordering::Release);
        assert_eq!(
            engine.synthesize_key(c"Return", |_| false, cancel).unwrap(),
            ResultSynthesis::StoppedPerReceiver
        );
        #[cfg(panic = "unwind")]
        assert!(matches!(
            engine.synthesize_key(c"a", |_| panic!("fallo de receptor de tecla"), cancel),
            Err(ErrorEspeak::PanicReceiver)
        ));
        assert!(matches!(
            engine.synthesize_with("sintetizar_tecla", |_| true, cancel, || 42),
            Err(ErrorEspeak::State {
                operation: "sintetizar_tecla",
                current_status: 42
            })
        ));
        check_voice(engine, c"texto posterior a la tecla", cancel);
        assert_eq!(engine.parameters_current().unwrap(), adjusted);
    }

    // A phrase that ends well also has to sound.
    fn check_voice(engine: &mut EngineEspeak, text: &CStr, cancel: &AtomicBool) {
        let mut has_signal = false;
        let receive = |block: &[i16]| {
            has_signal |= block.iter().any(|sample| *sample != 0);
            true
        };
        let outcome = engine.synthesize(text, receive, cancel).unwrap();
        assert_eq!(outcome, ResultSynthesis::Finished);
        assert!(has_signal, "{text:?} had no sound");
    }

    #[test]
    fn callback_validates_nulls_and_lengths() {
        let cancel = AtomicBool::new(false);
        let mut receiver = |samples: &[i16]| {
            assert_eq!(samples, &[1]);
            true
        };
        let mut context = Context {
            receiver: &mut receiver,
            cancel: &cancel,
            cause: None,
            crash: None,
        };
        let guard = Guard::install_project(&mut context);
        let mut demonstration: c_short = 1;
        // SAFETY: sample is initialized and lives during the callback. zero and nulls are validated
        // before reading; the context is only consulted after removing the guard.
        unsafe {
            assert_eq!(callback(ptr::null_mut(), 0, ptr::null_mut()), 0);
            assert_eq!(callback(&raw mut demonstration, 0, ptr::null_mut()), 0);
            assert_eq!(callback(&raw mut demonstration, 1, ptr::null_mut()), 0);
            assert_eq!(callback(ptr::null_mut(), 1, ptr::null_mut()), 1);
        }
        drop(guard);
        assert!(matches!(context.cause, Some(Cause::Invalidates)));
        context.cause = None;
        let guard = Guard::install_project(&mut context);
        // SAFETY: a negative length is rejected without accessing the sample.
        let outcome = unsafe { callback(&raw mut demonstration, -1, ptr::null_mut()) };
        assert_eq!(outcome, 1);
        drop(guard);
        assert!(matches!(context.cause, Some(Cause::Invalidates)));
    }
}
