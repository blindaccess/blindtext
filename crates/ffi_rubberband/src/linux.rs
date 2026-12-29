use std::ffi::{c_double, c_int, c_uint, c_void};
use std::ptr::NonNull;

use libloading::os::unix::{Library, RTLD_LOCAL, RTLD_NOW};

/// Maximum samples per call to `execute_processing`.
pub const MAXIMUM_BLOCK: usize = 256;
const OPTIONS: c_int = 0x0000_0001 | 0x0010_0000 | 0x0001_0000;
/// Rubber Band up to version 3 and since version 4, with the same functions.
const LIBRARIES: [&str; 2] = ["librubberband.so.2", "librubberband.so.3"];

type State = *mut c_void;
type Create = unsafe extern "C" fn(c_uint, c_uint, c_int, c_double, c_double) -> State;
type Destroy = unsafe extern "C" fn(State);
type Querying = unsafe extern "C" fn(State) -> c_uint;
type Processing = unsafe extern "C" fn(State, *const *const f32, c_uint, c_int);
type Extract = unsafe extern "C" fn(State, *const *mut f32, c_uint) -> c_uint;

struct Api {
    make: Create,
    destroy_value: Destroy,
    reset: unsafe extern "C" fn(State),
    version_engine: unsafe extern "C" fn(State) -> c_int,
    size_maximum: unsafe extern "C" fn(State, c_uint),
    pad: Querying,
    wait_delay: Querying,
    execute_processing: Processing,
    available_items: unsafe extern "C" fn(State) -> c_int,
    extract: Extract,
    _library: Library,
}

// Opens the version of this distribution. Without any, the error names the first one.
fn open_library() -> Result<Library, libloading::Error> {
    // SAFETY: Rubber Band is a system library whose initializers have no requirements.
    let open = |name| unsafe { Library::open(Some(name), RTLD_NOW | RTLD_LOCAL) };
    let [first, second] = LIBRARIES;
    open(first).or_else(|error| open(second).map_err(|_| error))
}

impl Api {
    fn load_data() -> Result<Self, libloading::Error> {
        let library = open_library()?;
        // SAFETY: the symbols are kept with their C API signatures while the library remains open.
        unsafe {
            macro_rules! symbol {
                ($object_name:literal) => {
                    *library.get(concat!($object_name, "\0").as_bytes())?
                };
            }
            Ok(Self {
                make: symbol!("rubberband_new"),
                destroy_value: symbol!("rubberband_delete"),
                reset: symbol!("rubberband_reset"),
                version_engine: symbol!("rubberband_get_engine_version"),
                size_maximum: symbol!("rubberband_set_max_process_size"),
                pad: symbol!("rubberband_get_preferred_start_pad"),
                wait_delay: symbol!("rubberband_get_start_delay"),
                execute_processing: symbol!("rubberband_process"),
                available_items: symbol!("rubberband_available"),
                extract: symbol!("rubberband_retrieve"),
                _library: library,
            })
        }
    }
}

/// Error loading, preparing or using the engine.
#[derive(Debug, thiserror::Error)]
pub enum ErrorRubberband {
    #[error("no se pudo cargar Rubber Band: {0}")]
    LibraryCollection(#[from] libloading::Error),
    #[error("frecuencia, factor de tono o relación temporal inválidos")]
    ParametersInvalid,
    #[error("Rubber Band no pudo crear el estado")]
    Creation,
    #[error("el motor de Rubber Band no es R2")]
    EngineIncompatible,
    #[error("el bloque supera el máximo permitido")]
    BlockExcessive,
    #[error("el flujo ya recibió el bloque final")]
    StreamFinished,
}

/// Available samples, or end of stream after flushing it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AvailableItems {
    Samples(usize),
    Completed,
}

/// Rubber Band mono state: short window, R2 and no worker threads.
pub struct EngineRubberband {
    current_status: NonNull<c_void>,
    api: Api,
    finished_job: bool,
}

impl EngineRubberband {
    /// Prepares an instance with pitch factor between 0,8 and 1,25 and time ratio between 0,55 and
    /// 1,5.
    ///
    /// # Errors
    /// Returns an error if the parameters, loading or creation are invalid.
    pub fn prepare(
        frequency: u32,
        factor_tone: f64,
        relation_time: f64,
    ) -> Result<Self, ErrorRubberband> {
        if frequency == 0
            || !factor_tone.is_finite()
            || !(0.8..=1.25).contains(&factor_tone)
            || !relation_time.is_finite()
            || !(0.55..=1.5).contains(&relation_time)
        {
            return Err(ErrorRubberband::ParametersInvalid);
        }
        let api = Api::load_data()?;
        // SAFETY: the parameters meet the C contract and the library lives in `api`.
        let current_status =
            unsafe { (api.make)(frequency, 1, OPTIONS, relation_time, factor_tone) };
        let current_status = NonNull::new(current_status).ok_or(ErrorRubberband::Creation)?;
        let engine = Self {
            current_status,
            api,
            finished_job: false,
        };
        // SAFETY: the newly created state is valid and exclusively owned.
        let version = unsafe { (engine.api.version_engine)(engine.current_status.as_ptr()) };
        if version != 2 {
            return Err(ErrorRubberband::EngineIncompatible);
        }
        // SAFETY: the state is valid and the limit is set before processing samples.
        unsafe { (engine.api.size_maximum)(engine.current_status.as_ptr(), 256) };
        Ok(engine)
    }

    /// Discards the previous stream and allows a new one to start.
    pub fn reset(&mut self) {
        // SAFETY: the exclusive reference protects the valid state.
        unsafe { (self.api.reset)(self.current_status.as_ptr()) };
        self.finished_job = false;
    }

    /// Number of silence samples to feed at the start.
    #[must_use]
    pub fn pad_initial(&self) -> usize {
        // SAFETY: the state remains alive and this query does not modify Rust buffers.
        unsafe { (self.api.pad)(self.current_status.as_ptr()) as usize }
    }

    /// Number of initial samples to discard from the output.
    #[must_use]
    pub fn initial_delay(&self) -> usize {
        // SAFETY: the state remains alive and this query does not modify Rust buffers.
        unsafe { (self.api.wait_delay)(self.current_status.as_ptr()) as usize }
    }

    /// Feeds up to 256 mono samples; the last block may be empty.
    ///
    /// # Errors
    /// Rejects oversized blocks and calls after the final block.
    pub fn execute_processing(
        &mut self,
        input_entry: &[f32],
        last_entry: bool,
    ) -> Result<(), ErrorRubberband> {
        if self.finished_job {
            return Err(ErrorRubberband::StreamFinished);
        }
        if input_entry.len() > MAXIMUM_BLOCK {
            return Err(ErrorRubberband::BlockExcessive);
        }
        let quantity =
            c_uint::try_from(input_entry.len()).map_err(|_| ErrorRubberband::BlockExcessive)?;
        let channels = [input_entry.as_ptr()];
        // SAFETY: there is a valid channel for the given length and the state is exclusive.
        unsafe {
            (self.api.execute_processing)(
                self.current_status.as_ptr(),
                channels.as_ptr(),
                quantity,
                c_int::from(last_entry),
            );
        }
        self.finished_job = last_entry;
        Ok(())
    }

    /// Queries the ready samples; `Completed` corresponds to the -1 of the C API.
    #[must_use]
    pub fn available_items(&self) -> AvailableItems {
        // SAFETY: the state is valid and the library stays loaded.
        let quantity = unsafe { (self.api.available_items)(self.current_status.as_ptr()) };
        match usize::try_from(quantity) {
            Ok(quantity) => AvailableItems::Samples(quantity),
            Err(_) => AvailableItems::Completed,
        }
    }

    /// Extracts up to the capacity of the destination and returns the samples written.
    pub fn extract(&mut self, output_result: &mut [f32]) -> usize {
        let quantity = c_uint::try_from(output_result.len()).unwrap_or(c_uint::MAX);
        let channels = [output_result.as_mut_ptr()];
        // SAFETY: the channel points to `quantity` writable samples and is not retained.
        unsafe {
            (self.api.extract)(self.current_status.as_ptr(), channels.as_ptr(), quantity) as usize
        }
    }
}

impl Drop for EngineRubberband {
    fn drop(&mut self) {
        // SAFETY: the state belongs to this instance, is destroyed once, and the library is still
        // open during the body of `drop`.
        unsafe { (self.api.destroy_value)(self.current_status.as_ptr()) };
    }
}
