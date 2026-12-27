use std::ffi::{CStr, c_char, c_int, c_void};
use std::marker::PhantomData;
use std::ptr::{self, NonNull};
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

use libloading::Library;

use crate::{ErrorLoad, ErrorLoop};

type StartPipewire = unsafe extern "C" fn(*mut c_int, *mut *mut *mut c_char);
type CreateLoop = unsafe extern "C" fn(*const c_char, *const c_void) -> *mut c_void;
type StartLoop = unsafe extern "C" fn(*mut c_void) -> c_int;
type FinishLoop = unsafe extern "C" fn(*mut c_void);

struct Api {
    // Keeps the symbols alive; the singleton is not destroyed on process exit.
    library: Library,
    make: CreateLoop,
    launch: StartLoop,
    halt: FinishLoop,
    destroy_value: FinishLoop,
}

static API: OnceLock<Result<Api, ErrorLoad>> = OnceLock::new();

fn load_api() -> Result<Api, ErrorLoad> {
    // SAFETY: the fixed system soname is loaded; its functions are used only with the signatures
    // from the official headers and the library is kept in Api.
    let library = unsafe { Library::new("libpipewire-0.3.so.0") }
        .map_err(|error| ErrorLoad::LibraryCollection(Arc::new(error)))?;
    // SAFETY: the names and signatures match pipewire/pipewire.h and pipewire/thread-loop.h; the
    // library stays alive alongside the pointers.
    let (init, make, launch, halt, destroy_value) = unsafe {
        let init: StartPipewire = *library
            .get(b"pw_init\0")
            .map_err(|error| ErrorLoad::Symbol(Arc::new(error)))?;
        let make: CreateLoop = *library
            .get(b"pw_thread_loop_new\0")
            .map_err(|error| ErrorLoad::Symbol(Arc::new(error)))?;
        let launch: StartLoop = *library
            .get(b"pw_thread_loop_start\0")
            .map_err(|error| ErrorLoad::Symbol(Arc::new(error)))?;
        let halt: FinishLoop = *library
            .get(b"pw_thread_loop_stop\0")
            .map_err(|error| ErrorLoad::Symbol(Arc::new(error)))?;
        let destroy_value: FinishLoop = *library
            .get(b"pw_thread_loop_destroy\0")
            .map_err(|error| ErrorLoad::Symbol(Arc::new(error)))?;
        (init, make, launch, halt, destroy_value)
    };
    // SAFETY: pw_init accepts both null arguments. OnceLock serializes this call and all symbols
    // were resolved before initializing.
    unsafe { init(ptr::null_mut(), ptr::null_mut()) };
    Ok(Api {
        library,
        make,
        launch,
        halt,
        destroy_value,
    })
}

/// Access to the initialized library, shared for the whole process session.
#[derive(Clone, Copy)]
pub struct LibraryPipewire(&'static Api);

impl LibraryPipewire {
    /// Loads and initializes only once; does not try to connect to the server. The first loading
    /// error is memorized until the process restarts.
    ///
    /// # Errors
    /// Returns the original error if the library or a required symbol is missing.
    pub fn load_data() -> Result<Self, ErrorLoad> {
        match API.get_or_init(load_api) {
            Ok(api) => Ok(Self(api)),
            Err(error) => Err(error.clone()),
        }
    }
}

/// Opaque loop, bound to the creating thread. Stopping or destroying it may wait for the internal
/// thread; it must not be done from a callback or from the audio path.
///
/// ```
/// fn needs_nothing<T>() {}
/// needs_nothing::<ffi_pipewire::LoopThread>();
/// ```
/// ```compile_fail,E0277
/// fn needs_send<T: Send>() {}
/// needs_send::<ffi_pipewire::LoopThread>();
/// ```
/// ```compile_fail,E0277
/// fn needs_sync<T: Sync>() {}
/// needs_sync::<ffi_pipewire::LoopThread>();
/// ```
pub struct LoopThread {
    api: &'static Api,
    event_loop: NonNull<c_void>,
    initialized: bool,
    _thread_creator: PhantomData<Rc<()>>,
}

impl LoopThread {
    /// Creates the loop without starting its thread.
    ///
    /// # Errors
    /// Returns an error if pipewire cannot create the loop.
    pub fn new_item(library: &LibraryPipewire, object_name: &CStr) -> Result<Self, ErrorLoop> {
        // SAFETY: name is a valid C string during the call and null properties are accepted by the
        // API; pipewire copies the name into the loop. The result is validated before use.
        let event_loop = unsafe { (library.0.make)(object_name.as_ptr(), ptr::null()) };
        let event_loop = NonNull::new(event_loop)
            .ok_or_else(|| ErrorLoop::Creation(std::io::Error::last_os_error()))?;
        Ok(Self {
            api: library.0,
            event_loop,
            initialized: false,
            _thread_creator: PhantomData,
        })
    }

    /// Starts the thread once; a repeated call does nothing.
    ///
    /// # Errors
    /// Returns the negative code reported by pipewire if the start fails.
    pub fn launch(&mut self) -> Result<(), ErrorLoop> {
        if self.initialized {
            return Ok(());
        }
        // SAFETY: the loop is alive and is only started while stopped; &mut self prevents
        // concurrent calls through this interface.
        let outcome = unsafe { (self.api.launch)(self.event_loop.as_ptr()) };
        if outcome < 0 {
            return Err(ErrorLoop::Start(outcome));
        }
        self.initialized = true;
        Ok(())
    }

    /// Stops the thread if started. May block while it ends.
    pub fn halt(&mut self) {
        if self.initialized {
            // SAFETY: the loop is alive, started, and its lock or any callback is not exposed from
            // this API; stop is called without holding that lock.
            unsafe { (self.api.halt)(self.event_loop.as_ptr()) };
            self.initialized = false;
        }
    }
}

impl Drop for LoopThread {
    fn drop(&mut self) {
        self.halt();
        // SAFETY: this object is the only owner and the thread is already stopped.
        unsafe { (self.api.destroy_value)(self.event_loop.as_ptr()) };
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod test_suite {
    use super::*;

    #[test]
    fn loads_runtime_or_reports_it_missing() {
        match LibraryPipewire::load_data() {
            Ok(_) => assert!(LibraryPipewire::load_data().is_ok()),
            Err(error) => {
                assert!(matches!(
                    error,
                    ErrorLoad::LibraryCollection(_) | ErrorLoad::Symbol(_)
                ));
                assert!(std::error::Error::source(&error).is_some());
            }
        }
    }

    #[test]
    fn real_cycle_requires_runtime() {
        let library = LibraryPipewire::load_data()
            .expect("la prueba real requiere libpipewire; consultar el error de carga");
        let mut event_loop = LoopThread::new_item(&library, c"blindtext-prueba").unwrap();
        event_loop.launch().unwrap();
        event_loop.launch().unwrap();
        event_loop.halt();
        event_loop.halt();
        event_loop.launch().unwrap();
    }
}

mod configuration;
mod output_result;
pub use configuration::ConfigurationOutput;
pub use output_result::{
    ErrorCreationOutput, ErrorStream, FailureOutput, ProcessAudio, StateOutput, StreamOutput,
    TimeOutput,
};
mod dictionary;
mod dimension;
mod value_format;
