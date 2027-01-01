mod accelerator;
mod execution;
mod ort_format;
mod tensors;

pub use accelerator::DeviceRequest;
pub use execution::{CancellationOnnx, ExecutionOnnx};

pub use tensors::{DataTensorOnnx, OutputTensorOnnx, TensorInputOnnx, ViewTensorF32};

use std::ffi::c_int;
use std::num::NonZeroU8;
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::abi::{Api, OrtEnv, OrtMemoryInfo, OrtSession, OrtSessionOptions, OrtThreadingOptions};
use super::abi::{EXECUTION_SEQUENTIAL, OPTIMIZATION_COMPLETE, RECORD_WARNINGS};
use super::runtime_resource::Resource;
use super::{ErrorOnnx, RuntimeOnnx};

/// What the global pool was created with, and how many environments use it.
static ENVIRONMENT_USE: Mutex<EnvironmentUse> = Mutex::new(EnvironmentUse {
    pool: None,
    users: 0,
});

/// ONNX Runtime keeps the pool of its first environment, so the others must ask for the same.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Pool {
    threads: NonZeroU8,
    without_active_wait: bool,
}

struct EnvironmentUse {
    pool: Option<Pool>,
    users: usize,
}

struct GuardEnvironment;

impl GuardEnvironment {
    /// Joins the environment in use, or starts one if there is none.
    fn acquire(pool: Pool) -> Result<Self, ErrorOnnx> {
        let mut current = environment_use();
        if current.pool.is_some_and(|other| other != pool) {
            return Err(ErrorOnnx::EnvironmentBusy);
        }
        current.pool = Some(pool);
        current.users += 1;
        Ok(Self)
    }
}

impl Drop for GuardEnvironment {
    fn drop(&mut self) {
        let mut current = environment_use();
        current.users -= 1;
        if current.users == 0 {
            current.pool = None;
        }
    }
}

fn environment_use() -> MutexGuard<'static, EnvironmentUse> {
    ENVIRONMENT_USE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

/// Pool used by a session. The number includes the thread that runs inference.
#[derive(Clone, Copy)]
pub enum ThreadsSession {
    SharedItems,
    Dedicated(NonZeroU8),
}

/// Global environment with a shared pool of explicit size.
pub struct EnvironmentOnnx<'runtime> {
    // The plugin leaves before the environment that registered it.
    accelerator: Option<accelerator::Accelerator<'runtime>>,
    memory_cpu: Resource<'runtime, OrtMemoryInfo>,
    environment: Resource<'runtime, OrtEnv>,
    runtime: &'runtime RuntimeOnnx,
    _guard: GuardEnvironment,
}

/// Initialized session whose environment, library and model remain alive.
///
/// ```compile_fail,E0597
/// # use std::num::NonZeroU8;
/// # use ffi_onnxruntime::{ThreadsSession, RuntimeOnnx};
/// // Keep the environment alive through session destruction.
/// fn session_outlives_environment(runtime: &RuntimeOnnx, model: &[u8]) {
///     let _session;
///     {
///         let environment = runtime.create_environment(NonZeroU8::MIN).unwrap();
///         _session = environment.create_session(model, ThreadsSession::SharedItems).unwrap();
///     }
/// }
/// ```
pub struct SessionOnnx<'environment> {
    session: Resource<'environment, OrtSession>,
    environment: &'environment EnvironmentOnnx<'environment>,
    _model: &'environment [u8],
}

impl RuntimeOnnx {
    /// Configures the global pool shared by this environment's sessions.
    ///
    /// # Errors
    ///
    /// Returns an error if an environment in use has another configuration or the API fails.
    pub fn create_environment(
        &self,
        threads_intra: NonZeroU8,
    ) -> Result<EnvironmentOnnx<'_>, ErrorOnnx> {
        self.create_environment_configured(threads_intra, false)
    }

    /// Creates the global pool with active spinning disabled from its initialization.
    ///
    /// # Errors
    /// Returns an error if an environment in use has another configuration or the API fails.
    pub fn create_environment_without_wait_active(
        &self,
        threads_intra: NonZeroU8,
    ) -> Result<EnvironmentOnnx<'_>, ErrorOnnx> {
        self.create_environment_configured(threads_intra, true)
    }

    fn create_environment_configured(
        &self,
        threads_intra: NonZeroU8,
        disable_wait_active: bool,
    ) -> Result<EnvironmentOnnx<'_>, ErrorOnnx> {
        let guard = GuardEnvironment::acquire(Pool {
            threads: threads_intra,
            without_active_wait: disable_wait_active,
        })?;
        let api = self.api();
        let options = prepare_threads_global(api, threads_intra, disable_wait_active)?;
        // SAFETY: the options and the API live during environment creation.
        let environment = api.acquire(
            "CreateEnvWithGlobalThreadPools",
            api.release_environment,
            |output_result| unsafe {
                (api.create_environment)(
                    RECORD_WARNINGS,
                    c"blindtext".as_ptr(),
                    options.pointer(),
                    output_result,
                )
            },
        )?;
        drop(options);
        // SAFETY: environment is owned by this method and is freed with this same API.
        let current_status = unsafe { (api.turn_off_telemetry)(environment.pointer()) };
        api.verify_project("DisableTelemetryEvents", current_status)?;
        let memory_cpu = tensors::memory_cpu(api)?;
        Ok(EnvironmentOnnx {
            accelerator: None,
            memory_cpu,
            environment,
            runtime: self,
            _guard: guard,
        })
    }
}

fn prepare_threads_global(
    api: &Api,
    threads_intra: NonZeroU8,
    disable_wait_active: bool,
) -> Result<Resource<'_, OrtThreadingOptions>, ErrorOnnx> {
    // SAFETY: each setting uses its own options created with this same API.
    unsafe {
        let options = api.acquire(
            "CreateThreadingOptions",
            api.release_options_threads,
            |output_result| (api.create_options_threads)(output_result),
        )?;
        let pointer = options.pointer();
        api.verify_project(
            "SetGlobalIntraOpNumThreads",
            (api.threads_intra_global)(pointer, c_int::from(threads_intra.get())),
        )?;
        api.verify_project(
            "SetGlobalInterOpNumThreads",
            (api.threads_inter_global)(pointer, 1),
        )?;
        if disable_wait_active {
            api.verify_project(
                "SetGlobalSpinControl",
                (api.control_wait_global)(pointer, 0),
            )?;
        }
        Ok(options)
    }
}

impl EnvironmentOnnx<'_> {
    /// Loads the model with the CPU provider, sequential execution and complete optimization.
    ///
    /// # Errors
    ///
    /// Returns an error if ONNX Runtime rejects the options or the model.
    pub fn create_session<'session>(
        &'session self,
        model: &'session [u8],
        threads: ThreadsSession,
    ) -> Result<SessionOnnx<'session>, ErrorOnnx> {
        self.create_session_configured(model, threads, |_, _| Ok(()))
    }

    fn create_session_configured<'session>(
        &'session self,
        model: &'session [u8],
        threads: ThreadsSession,
        configure: impl FnOnce(&Api, &Resource<'_, OrtSessionOptions>) -> Result<(), ErrorOnnx>,
    ) -> Result<SessionOnnx<'session>, ErrorOnnx> {
        let api = self.runtime.api();
        let options = prepare_session(api, threads)?;
        configure(api, &options)?;
        // SAFETY: the model is lent to the session. The options and environment live during the
        // call and the API keeps the configuration it needs.
        let session = api.acquire(
            "CreateSessionFromArray",
            api.release_session,
            |output_result| unsafe {
                (api.create_session)(
                    self.environment.pointer(),
                    model.as_ptr().cast(),
                    model.len(),
                    options.pointer(),
                    output_result,
                )
            },
        )?;
        Ok(SessionOnnx {
            session,
            environment: self,
            _model: model,
        })
    }
}

fn prepare_session(
    api: &Api,
    threads: ThreadsSession,
) -> Result<Resource<'_, OrtSessionOptions>, ErrorOnnx> {
    // SAFETY: the options belong to this call and all settings use the same live API.
    unsafe {
        let options = api.acquire(
            "CreateSessionOptions",
            api.release_options_session,
            |output_result| (api.create_options_session)(output_result),
        )?;
        let pointer = options.pointer();
        api.verify_project(
            "SetSessionExecutionMode",
            (api.mode_execution)(pointer, EXECUTION_SEQUENTIAL),
        )?;
        api.verify_project(
            "SetSessionGraphOptimizationLevel",
            (api.optimization)(pointer, OPTIMIZATION_COMPLETE),
        )?;
        match threads {
            ThreadsSession::SharedItems => api.verify_project(
                "DisablePerSessionThreads",
                (api.disable_threads_dedicated)(pointer),
            )?,
            ThreadsSession::Dedicated(intra) => {
                api.verify_project(
                    "SetIntraOpNumThreads",
                    (api.threads_intra_session)(pointer, c_int::from(intra.get())),
                )?;
                api.verify_project(
                    "SetInterOpNumThreads",
                    (api.threads_inter_session)(pointer, 1),
                )?;
            }
        }
        Ok(options)
    }
}

impl SessionOnnx<'_> {
    /// Queries how many inputs the model declares.
    ///
    /// # Errors
    ///
    /// Propagates the ONNX Runtime error if the query fails.
    pub fn amount_entries(&self) -> Result<usize, ErrorOnnx> {
        let api = self.environment.runtime.api();
        let mut quantity = 0;
        // SAFETY: the session lives and count is a writable output of type size_t.
        let current_status =
            unsafe { (api.amount_entries)(self.session.pointer(), &raw mut quantity) };
        api.verify_project("SessionGetInputCount", current_status)?;
        Ok(quantity)
    }

    /// Queries how many outputs the model declares.
    ///
    /// # Errors
    ///
    /// Propagates the ONNX Runtime error if the query fails.
    pub fn amount_outputs(&self) -> Result<usize, ErrorOnnx> {
        let api = self.environment.runtime.api();
        let mut quantity = 0;
        // SAFETY: the session lives and count is a writable output of type size_t.
        let current_status =
            unsafe { (api.amount_outputs)(self.session.pointer(), &raw mut quantity) };
        api.verify_project("SessionGetOutputCount", current_status)?;
        Ok(quantity)
    }
}

#[cfg(test)]
mod test_suite {
    use std::cell::RefCell;
    use std::ffi::c_int;
    use std::mem::{self, MaybeUninit};
    use std::ptr;

    use super::super::abi::{Api, OrtSessionOptions, State};
    use super::{ErrorOnnx, GuardEnvironment, NonZeroU8, Pool, ThreadsSession, prepare_session};

    thread_local! {
        /// What was asked for a session, in order.
        static ASKED: RefCell<Vec<(&'static str, c_int)>> = const { RefCell::new(Vec::new()) };
    }

    fn note(name: &'static str, value: c_int) -> State {
        ASKED.with_borrow_mut(|asked| asked.push((name, value)));
        ptr::null_mut()
    }

    // No other function of the library has a place in this test.
    unsafe extern "C" fn unexpected() {
        std::process::abort();
    }

    unsafe extern "C" fn create(options: *mut *mut OrtSessionOptions) -> State {
        // SAFETY: the caller lends a place for the pointer, which nobody reads through.
        unsafe { *options = ptr::NonNull::dangling().as_ptr() };
        ptr::null_mut()
    }

    unsafe extern "C" fn release(_: *mut OrtSessionOptions) {}

    unsafe extern "C" fn setting(_: *mut OrtSessionOptions, _: c_int) -> State {
        ptr::null_mut()
    }

    unsafe extern "C" fn intra(_: *mut OrtSessionOptions, threads: c_int) -> State {
        note("intra", threads)
    }

    unsafe extern "C" fn inter(_: *mut OrtSessionOptions, threads: c_int) -> State {
        note("inter", threads)
    }

    unsafe extern "C" fn share(_: *mut OrtSessionOptions) -> State {
        note("shared", 0)
    }

    // The table of a library that only prepares sessions, and writes down how.
    fn recording_api() -> Api {
        const SLOT: usize = size_of::<unsafe extern "C" fn()>();
        const { assert!(size_of::<Api>().is_multiple_of(SLOT)) };
        let mut table = MaybeUninit::<Api>::uninit();
        let slots = table.as_mut_ptr().cast::<unsafe extern "C" fn()>();
        for slot in 0..size_of::<Api>() / SLOT {
            // SAFETY: the table only has function pointers, and this place is inside of it.
            unsafe { slots.add(slot).write(unexpected) };
        }
        // SAFETY: every slot has a function, and the ones that are called are replaced below.
        let mut api = unsafe { table.assume_init() };
        api.create_options_session = create;
        api.release_options_session = release;
        api.mode_execution = setting;
        api.optimization = setting;
        api.threads_intra_session = intra;
        api.threads_inter_session = inter;
        api.disable_threads_dedicated = share;
        api
    }

    // A session of its own threads asks for them, and the other one for the shared ones.
    #[test]
    fn each_kind_of_session_asks_for_its_threads() {
        let api = recording_api();
        let dedicated = ThreadsSession::Dedicated(NonZeroU8::new(3).unwrap());
        for (threads, expected) in [
            (ThreadsSession::SharedItems, vec![("shared", 0)]),
            (dedicated, vec![("intra", 3), ("inter", 1)]),
        ] {
            assert!(prepare_session(&api, threads).is_ok());
            assert_eq!(ASKED.with_borrow_mut(mem::take), expected);
        }
    }

    #[test]
    fn environments_share_only_the_same_pool() {
        let pool = |threads, without_active_wait| Pool {
            threads: NonZeroU8::new(threads).unwrap(),
            without_active_wait,
        };
        let first = GuardEnvironment::acquire(pool(2, false)).unwrap();
        let second = GuardEnvironment::acquire(pool(2, false)).unwrap();
        for other in [pool(1, false), pool(2, true)] {
            assert!(matches!(
                GuardEnvironment::acquire(other),
                Err(ErrorOnnx::EnvironmentBusy)
            ));
        }
        drop(first);
        assert!(GuardEnvironment::acquire(pool(1, false)).is_err());
        drop(second);
        assert!(GuardEnvironment::acquire(pool(1, false)).is_ok());
    }
}
