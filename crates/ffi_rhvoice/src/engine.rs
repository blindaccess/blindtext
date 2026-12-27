use std::ffi::{CStr, c_int, c_uint, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::{self, NonNull};
use std::slice;

use thiserror::Error;

use crate::abi::{Api, Notifications, Parameters, Start};

const TEXT: c_int = 0;
const CHARACTERS: c_int = 2;

#[derive(Debug, Error)]
pub enum ErrorRhvoice {
    #[error("rhvoice.biblioteca")]
    LibraryCollection(#[source] libloading::Error),
    #[error("rhvoice.motor")]
    Engine,
    #[error("rhvoice.mateo_ausente")]
    MateoAbsent,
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
    speed: f64,
}

impl EngineRhvoice {
    /// Loads Mateo and gets its frequency from a warm-up synthesis.
    ///
    /// A speed of 1.0 is the voice's own.
    ///
    /// # Errors
    /// Fails if the library or Mateo is missing, or if the engine does not produce valid PCM.
    pub fn make(project_data: Option<&CStr>, speed: f64) -> Result<Self, ErrorRhvoice> {
        let api = Api::load_data().map_err(ErrorRhvoice::LibraryCollection)?;
        let startup_state = Start {
            project_data: project_data.map_or(ptr::null(), CStr::as_ptr),
            configuration: ptr::null(),
            resources: ptr::null(),
            alerts: Notifications::new_entries(frequency, audio),
            options: 1,
        };
        // SAFETY: start and the optional path live during the call. RHVoice copies the fields.
        let engine = NonNull::new(unsafe { (api.create_engine)(&raw const startup_state) })
            .ok_or(ErrorRhvoice::Engine)?;
        let mut instance = Self {
            api,
            engine,
            frequency: 0,
            speed,
        };
        if !instance.has_mateo() {
            return Err(ErrorRhvoice::MateoAbsent);
        }
        let mut audible = false;
        let mut receive = |samples: &[i16]| {
            audible |= samples.iter().any(|&demonstration| demonstration != 0);
            true
        };
        instance.frequency = instance.emit(c"Hola", TEXT, &mut receive)?.frequency;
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
        spoken_text: &CStr,
        spell: bool,
        mut receive: impl FnMut(&[i16]) -> bool,
    ) -> Result<bool, ErrorRhvoice> {
        if spoken_text.is_empty() {
            return Ok(true);
        }
        Ok(!self
            .emit(
                spoken_text,
                if spell { CHARACTERS } else { TEXT },
                &mut receive,
            )?
            .cancelled_request)
    }

    fn has_mateo(&self) -> bool {
        // SAFETY: the engine is alive. RHVoice keeps the table and its strings until destroyed.
        unsafe {
            let quantity = (self.api.amount_profiles)(self.engine.as_ptr()) as usize;
            let profiles = (self.api.profiles)(self.engine.as_ptr());
            if quantity == 0 || profiles.is_null() {
                return false;
            }
            slice::from_raw_parts(profiles, quantity)
                .iter()
                .any(|&user_profile| {
                    !user_profile.is_null() && CStr::from_ptr(user_profile) == c"Mateo"
                })
        }
    }

    fn emit<'a>(
        &self,
        spoken_text: &CStr,
        value_type: c_int,
        receive: &'a mut dyn FnMut(&[i16]) -> bool,
    ) -> Result<Context<'a>, ErrorRhvoice> {
        let sequence_length =
            c_uint::try_from(spoken_text.count_bytes()).map_err(|_| ErrorRhvoice::Length)?;
        let parameters = Parameters::mateo(self.speed);
        let mut context = Context {
            frequency: self.frequency,
            receive,
            cancelled_request: false,
            error: None,
        };
        // SAFETY: the message lives within the call and is destroyed by the same API. RHVoice keeps
        // the context pointer only for the message's lifetime.
        let outcome = unsafe {
            let correspondence = (self.api.create_message)(
                self.engine.as_ptr(),
                spoken_text.as_ptr(),
                sequence_length,
                value_type,
                &raw const parameters,
                (&raw mut context).cast(),
            );
            if correspondence.is_null() {
                return Err(ErrorRhvoice::MessageText);
            }
            let outcome = (self.api.speak)(correspondence);
            (self.api.destroy_message)(correspondence);
            outcome
        };
        if let Some(error) = context.error.take() {
            return Err(error);
        }
        if outcome == 0 && !context.cancelled_request {
            return Err(ErrorRhvoice::Synthesis);
        }
        Ok(context)
    }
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
        Err(_) => {
            context.error = Some(ErrorRhvoice::Callback);
            0
        }
    }
}
