use std::any::Any;
use std::ffi::{CStr, CString, c_int, c_uint, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::ptr::{self, NonNull};
use std::slice;

use thiserror::Error;

use crate::abi::{Api, Notifications, Parameters, Start};

const TEXT: c_int = 0;
const CHARACTERS: c_int = 2;
/// What a voice of any language can say when it starts.
const WARMUP: &CStr = c"1";
/// The voice that speaks when no other was asked for.
const USUAL_VOICE: &CStr = c"Mateo";

#[derive(Debug, Error)]
pub enum ErrorRhvoice {
    #[error("rhvoice.biblioteca")]
    LibraryCollection(#[source] libloading::Error),
    #[error("rhvoice.motor")]
    Engine,
    #[error("rhvoice.voz_ausente")]
    VoiceAbsent,
    #[error("rhvoice.longitud")]
    Length,
    #[error("rhvoice.mensaje")]
    MessageText,
    #[error("rhvoice.sintesis")]
    Synthesis,
    #[error("rhvoice.frecuencia")]
    Frequency,
    #[error("rhvoice.callback")]
    Callback,
}

/// `RHVoice` instance that keeps its library and is used on a single thread.
pub struct EngineRhvoice {
    api: Api,
    engine: NonNull<c_void>,
    frequency: u32,
    voice: CString,
    speed: f64,
}

/// What an engine needs to start.
#[derive(Clone, Debug)]
pub struct RequestRhvoice {
    /// The folder with the libraries; without them, the installed ones are used.
    pub libraries: Option<PathBuf>,
    /// The folder with every language and voice; without it, the one of the library.
    pub data: Option<CString>,
    /// The folders of other languages and voices.
    pub resources: Vec<CString>,
    /// The name of the voice; without it, Mateo, or the first one if he is not there.
    pub voice: Option<CString>,
    /// A speed of 1.0 is the voice's own.
    pub speed: f64,
}

impl EngineRhvoice {
    /// Loads the voice and gets its frequency from a warm-up synthesis.
    ///
    /// # Errors
    /// Fails if the library or the voice is missing, or if the engine does not produce valid PCM.
    pub fn make(request: &RequestRhvoice) -> Result<Self, ErrorRhvoice> {
        let api = Api::load_data(request.libraries.as_deref())
            .map_err(ErrorRhvoice::LibraryCollection)?;
        let resources: Vec<_> = request
            .resources
            .iter()
            .map(|path| path.as_ptr())
            .chain([ptr::null()])
            .collect();
        let startup_state = Start {
            project_data: request.data.as_deref().map_or(ptr::null(), CStr::as_ptr),
            configuration: ptr::null(),
            resources: resources.as_ptr(),
            alerts: Notifications::new(frequency, audio),
            options: 1,
        };
        // SAFETY: start and its paths live during the call, and the list of resources ends in null.
        // RHVoice copies the fields.
        let engine = NonNull::new(unsafe { (api.create_engine)(&raw const startup_state) })
            .ok_or(ErrorRhvoice::Engine)?;
        let mut instance = Self {
            api,
            engine,
            frequency: 0,
            voice: CString::default(),
            speed: request.speed,
        };
        instance.voice = instance
            .choose_voice(request.voice.as_deref())
            .ok_or(ErrorRhvoice::VoiceAbsent)?;
        let mut audible = false;
        let mut receive = |samples: &[i16]| {
            audible |= samples.iter().any(|&demonstration| demonstration != 0);
            true
        };
        instance.frequency = instance.emit(WARMUP, TEXT, &mut receive)?.frequency;
        if instance.frequency == 0 || !audible {
            return Err(ErrorRhvoice::Frequency);
        }
        Ok(instance)
    }

    #[must_use]
    pub fn frequency(&self) -> u32 {
        self.frequency
    }

    /// Publishes mono PCM as it is received. Returns false if the consumer cut the audio.
    ///
    /// # Errors
    /// Fails if `RHVoice` cannot synthesize or changes the frequency announced at startup.
    pub fn synthesize(
        &mut self,
        text: &CStr,
        spell: bool,
        mut receive: impl FnMut(&[i16]) -> bool,
    ) -> Result<bool, ErrorRhvoice> {
        if text.is_empty() {
            return Ok(true);
        }
        Ok(!self
            .emit(text, if spell { CHARACTERS } else { TEXT }, &mut receive)?
            .cancelled_request)
    }

    // The voice of this name, or the usual one, or any other.
    fn choose_voice(&self, wanted: Option<&CStr>) -> Option<CString> {
        // SAFETY: the engine is alive. RHVoice keeps the table and its strings until destroyed.
        let voices: Vec<&CStr> = unsafe {
            let quantity = (self.api.amount_profiles)(self.engine.as_ptr()) as usize;
            let profiles = (self.api.profiles)(self.engine.as_ptr());
            if quantity == 0 || profiles.is_null() {
                return None;
            }
            slice::from_raw_parts(profiles, quantity)
                .iter()
                .filter(|voice| !voice.is_null())
                .map(|&voice| CStr::from_ptr(voice))
                .collect()
        };
        let named = |name: &CStr| voices.iter().find(|voice| **voice == name);
        let chosen = match wanted {
            Some(name) => named(name),
            None => named(USUAL_VOICE).or_else(|| voices.first()),
        };
        chosen.map(|&voice| voice.to_owned())
    }

    fn emit<'a>(
        &self,
        text: &CStr,
        value_type: c_int,
        receive: &'a mut dyn FnMut(&[i16]) -> bool,
    ) -> Result<Context<'a>, ErrorRhvoice> {
        let sequence_length =
            c_uint::try_from(text.count_bytes()).map_err(|_| ErrorRhvoice::Length)?;
        let parameters = Parameters::new(&self.voice, self.speed);
        let mut context = Context {
            frequency: self.frequency,
            receive,
            cancelled_request: false,
            error: None,
            payload: None,
        };
        // SAFETY: the message lives within the call and is destroyed by the same API. RHVoice keeps
        // the context pointer only for the message's lifetime.
        unsafe {
            let correspondence = (self.api.create_message)(
                self.engine.as_ptr(),
                text.as_ptr(),
                sequence_length,
                value_type,
                &raw const parameters,
                (&raw mut context).cast(),
            );
            if correspondence.is_null() {
                return Err(ErrorRhvoice::MessageText);
            }
            let calls = (self.api.speak, self.api.destroy_message);
            speak_message(calls, correspondence, &raw mut context)?;
        }
        Ok(context)
    }
}

/// What the library does with a message: it speaks it, and then destroys it.
type MessageCalls = (
    unsafe extern "C" fn(*mut c_void) -> c_int,
    unsafe extern "C" fn(*mut c_void),
);

// Speak a message and destroy it. What a panic of the receiver carried is dropped only then, and it is an
// error like any other.
//
// SAFETY: the message and its context have to be alive, and nobody else may use either of them.
unsafe fn speak_message(
    (speak, destroy): MessageCalls,
    message: *mut c_void,
    context: *mut Context<'_>,
) -> Result<(), ErrorRhvoice> {
    // SAFETY: the caller gives a message that is alive, which ends here.
    let outcome = unsafe {
        let outcome = speak(message);
        destroy(message);
        outcome
    };
    // SAFETY: the library does not use the context once its message is gone.
    let context = unsafe { &mut *context };
    if let Some(payload) = context.payload.take() {
        release_payload(payload);
    }
    if let Some(error) = context.error.take() {
        return Err(error);
    }
    if outcome == 0 && !context.cancelled_request {
        return Err(ErrorRhvoice::Synthesis);
    }
    Ok(())
}

impl Drop for EngineRhvoice {
    fn drop(&mut self) {
        // SAFETY: unique handle, obtained from this library and still alive.
        unsafe { (self.api.destroy_engine)(self.engine.as_ptr()) };
    }
}

struct Context<'a> {
    frequency: u32,
    receive: &'a mut dyn FnMut(&[i16]) -> bool,
    cancelled_request: bool,
    error: Option<ErrorRhvoice>,
    /// what a panic of `receive` carried, which is dropped once the library has returned.
    payload: Option<Box<dyn Any + Send>>,
}

// Drop what a panic carried. Its own drop may panic again, and what that one carries is left.
fn release_payload(payload: Box<dyn Any + Send>) {
    if let Err(second) = catch_unwind(AssertUnwindSafe(|| drop(payload))) {
        std::mem::forget(second);
    }
}

extern "C" fn frequency(frequency: c_int, context: *mut c_void) -> c_int {
    // SAFETY: RHVoice calls synchronously with the emit pointer, without re-entry.
    let Some(context) = (unsafe { context.cast::<Context<'_>>().as_mut() }) else {
        return 0;
    };
    let Ok(frequency) = u32::try_from(frequency) else {
        context.error = Some(ErrorRhvoice::Frequency);
        return 0;
    };
    if frequency == 0 || (context.frequency != 0 && context.frequency != frequency) {
        context.error = Some(ErrorRhvoice::Frequency);
        return 0;
    }
    context.frequency = frequency;
    1
}

extern "C" fn audio(samples: *const i16, quantity: c_uint, context: *mut c_void) -> c_int {
    // SAFETY: RHVoice keeps the emit context and the PCM block during the callback.
    let Some(context) = (unsafe { context.cast::<Context<'_>>().as_mut() }) else {
        return 0;
    };
    if context.error.is_some() || context.cancelled_request {
        return 0;
    }
    if quantity == 0 {
        return 1;
    }
    if samples.is_null() {
        context.error = Some(ErrorRhvoice::Callback);
        return 0;
    }
    // SAFETY: the mono block contains count valid i16 samples until audio returns.
    let samples = unsafe { slice::from_raw_parts(samples, quantity as usize) };
    match catch_unwind(AssertUnwindSafe(|| (context.receive)(samples))) {
        Ok(true) => 1,
        Ok(false) => {
            context.cancelled_request = true;
            0
        }
        Err(payload) => {
            // dropping it could panic again, which in here would abort the process
            context.payload = Some(payload);
            context.error = Some(ErrorRhvoice::Callback);
            0
        }
    }
}

#[cfg(test)]
#[allow(clippy::panic)]
mod test_suite {
    use std::panic::panic_any;
    use std::sync::Arc;

    use super::*;

    std::thread_local! {
        /// The library destroyed the message of this test.
        static IS_DESTROYED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    // Give a sample to the callback, as the library does while it speaks.
    unsafe extern "C" fn speak(message: *mut c_void) -> c_int {
        let samples = [1_i16];
        audio(samples.as_ptr(), 1, message)
    }

    unsafe extern "C" fn destroy(_: *mut c_void) {
        IS_DESTROYED.set(true);
    }

    // Say something with a receiver that panics, and give the error of the engine.
    fn error_of(receive: &mut dyn FnMut(&[i16]) -> bool) -> Option<ErrorRhvoice> {
        let mut context = Context {
            frequency: 24_000,
            receive,
            cancelled_request: false,
            error: None,
            payload: None,
        };
        let context = &raw mut context;
        // SAFETY: the message of the test is the context itself, which lives until the end.
        unsafe { speak_message((speak, destroy), context.cast(), context) }.err()
    }

    /// Its drop needs the message to be already gone, because the library could still use it.
    struct PanicsOnDrop;

    impl Drop for PanicsOnDrop {
        fn drop(&mut self) {
            assert!(IS_DESTROYED.get(), "the library still had the message");
            IS_DESTROYED.set(false);
            panic!("the second panic");
        }
    }

    // A second panic inside the callback would abort the whole test process, and one after it would leave
    // the engine without its error.
    #[test]
    fn a_panic_whose_value_panics_on_drop_is_only_an_error() {
        let error = error_of(&mut |_| panic_any(PanicsOnDrop));
        assert!(matches!(error, Some(ErrorRhvoice::Callback)));
        assert!(!IS_DESTROYED.get(), "nobody dropped what the panic carried");
    }

    // What the panic carried is not kept after the error.
    #[test]
    fn what_a_panic_carries_is_dropped() {
        let resource = Arc::new(());
        let given = Arc::clone(&resource);
        let error = error_of(&mut |_| panic_any(Arc::clone(&given)));
        assert!(matches!(error, Some(ErrorRhvoice::Callback)));
        drop(given);
        assert_eq!(Arc::strong_count(&resource), 1);
    }
}
