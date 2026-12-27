//! Part of the C table of ONNX Runtime 1.31.1 used by Blindtext. Derived from `onnxruntime_c_api.h`
//! (Microsoft Corporation, MIT).

use std::ffi::{c_char, c_int, c_uint, c_void};

pub(super) const VERSION: &str = "1.31.1";
pub(super) const VERSION_API: c_uint = 31;
pub(super) const RECORD_WARNINGS: c_int = 2;
pub(super) const EXECUTION_SEQUENTIAL: c_int = 0;
pub(super) const OPTIMIZATION_COMPLETE: c_int = 99;
pub(super) const ALLOCATOR_ARENA: c_int = 1;
pub(super) const MEMORY_DEFAULT: c_int = 0;
pub(super) const DEVICE_CPU: c_int = 0;
pub(super) const MEMORY_HOST_ACCESSIBLE: c_int = 5;
pub(super) const TENSOR_F32: c_int = 1;
pub(super) const TENSOR_I64: c_int = 7;

macro_rules! opaque {
    ($($value_type:ident),+ $(,)?) => {
        $(
            #[repr(C)]
            pub(super) struct $value_type {
                _private: [u8; 0],
            }
        )+
    };
}

opaque!(
    OrtEnv,
    OrtMemoryInfo,
    OrtRunOptions,
    OrtStatus,
    OrtSession,
    OrtSessionOptions,
    OrtThreadingOptions,
    OrtEpDevice,
    OrtKeyValuePairs,
    OrtValue,
);

pub(super) type State = *mut OrtStatus;
pub(super) type ReleaseKey<T> = unsafe extern "C" fn(*mut T);
type Checkbox = Option<unsafe extern "C" fn()>;

#[repr(C)]
pub(super) struct ApiBase {
    pub(super) get_api: unsafe extern "C" fn(c_uint) -> *const Api,
    pub(super) get_version: unsafe extern "C" fn() -> *const c_char,
}

pub(super) type GetBase = unsafe extern "C" fn() -> *const ApiBase;

// The gaps keep the function slots that Blindtext does not use. The positions were checked against
// offsetof(OrtApi, function) in the header of tag v1.31.1.
#[repr(C)]
pub(super) struct Api {
    _cells_0: [Checkbox; 1],
    pub(super) code_error: unsafe extern "C" fn(*const OrtStatus) -> c_int,
    pub(super) message_error: unsafe extern "C" fn(*const OrtStatus) -> *const c_char,
    _cells_3_to_5: [Checkbox; 3],
    pub(super) turn_off_telemetry: unsafe extern "C" fn(*const OrtEnv) -> State,
    _cells_7: [Checkbox; 1],
    pub(super) create_session: unsafe extern "C" fn(
        *const OrtEnv,
        *const c_void,
        usize,
        *const OrtSessionOptions,
        *mut *mut OrtSession,
    ) -> State,
    pub(super) execute: unsafe extern "C" fn(
        *mut OrtSession,
        *const OrtRunOptions,
        *const *const c_char,
        *const *const OrtValue,
        usize,
        *const *const c_char,
        usize,
        *mut *mut OrtValue,
    ) -> State,
    pub(super) create_options_session: unsafe extern "C" fn(*mut *mut OrtSessionOptions) -> State,
    _cells_11_to_12: [Checkbox; 2],
    pub(super) mode_execution: unsafe extern "C" fn(*mut OrtSessionOptions, c_int) -> State,
    _cells_14_to_22: [Checkbox; 9],
    pub(super) optimization: unsafe extern "C" fn(*mut OrtSessionOptions, c_int) -> State,
    pub(super) threads_intra_session: unsafe extern "C" fn(*mut OrtSessionOptions, c_int) -> State,
    pub(super) threads_inter_session: unsafe extern "C" fn(*mut OrtSessionOptions, c_int) -> State,
    _cells_26_to_29: [Checkbox; 4],
    pub(super) amount_entries: unsafe extern "C" fn(*const OrtSession, *mut usize) -> State,
    pub(super) amount_outputs: unsafe extern "C" fn(*const OrtSession, *mut usize) -> State,
    _cells_32_to_38: [Checkbox; 7],
    pub(super) create_options_execution: unsafe extern "C" fn(*mut *mut OrtRunOptions) -> State,
    _cells_40_to_45: [Checkbox; 6],
    pub(super) request_cutoff: unsafe extern "C" fn(*mut OrtRunOptions) -> State,
    _cells_47_to_48: [Checkbox; 2],
    pub(super) create_tensor: unsafe extern "C" fn(
        *const OrtMemoryInfo,
        *mut c_void,
        usize,
        *const i64,
        usize,
        c_int,
        *mut *mut OrtValue,
    ) -> State,
    pub(super) is_tensor: unsafe extern "C" fn(*const OrtValue, *mut c_int) -> State,
    _cells_51_to_68: [Checkbox; 18],
    pub(super) create_memory_cpu:
        unsafe extern "C" fn(c_int, c_int, *mut *mut OrtMemoryInfo) -> State,
    _cells_70_to_91: [Checkbox; 22],
    pub(super) release_environment: ReleaseKey<OrtEnv>,
    pub(super) release_state: ReleaseKey<OrtStatus>,
    pub(super) release_memory_cpu: ReleaseKey<OrtMemoryInfo>,
    pub(super) release_session: ReleaseKey<OrtSession>,
    pub(super) release_value: ReleaseKey<OrtValue>,
    pub(super) release_options_execution: ReleaseKey<OrtRunOptions>,
    _cells_98_to_99: [Checkbox; 2],
    pub(super) release_options_session: ReleaseKey<OrtSessionOptions>,
    _cells_101_to_118: [Checkbox; 18],
    pub(super) create_environment: unsafe extern "C" fn(
        c_int,
        *const c_char,
        *const OrtThreadingOptions,
        *mut *mut OrtEnv,
    ) -> State,
    pub(super) disable_threads_dedicated: unsafe extern "C" fn(*mut OrtSessionOptions) -> State,
    pub(super) create_options_threads: unsafe extern "C" fn(*mut *mut OrtThreadingOptions) -> State,
    pub(super) release_options_threads: ReleaseKey<OrtThreadingOptions>,
    _cells_123_to_129: [Checkbox; 7],
    pub(super) configure_session:
        unsafe extern "C" fn(*mut OrtSessionOptions, *const c_char, *const c_char) -> State,
    _cells_131_to_146: [Checkbox; 16],
    pub(super) threads_intra_global: unsafe extern "C" fn(*mut OrtThreadingOptions, c_int) -> State,
    pub(super) threads_inter_global: unsafe extern "C" fn(*mut OrtThreadingOptions, c_int) -> State,
    pub(super) control_wait_global: unsafe extern "C" fn(*mut OrtThreadingOptions, c_int) -> State,
    _cells_150_to_193: [Checkbox; 44],
    pub(super) memory_tensor:
        unsafe extern "C" fn(*const OrtValue, *mut *const OrtMemoryInfo) -> State,
    _cells_195_to_224: [Checkbox; 30],
    pub(super) device_memory: unsafe extern "C" fn(*const OrtMemoryInfo, *mut c_int),
    _cells_226_to_296: [Checkbox; 71],
    pub(super) metadata_value:
        unsafe extern "C" fn(*const OrtKeyValuePairs, *const c_char) -> *const c_char,
    _cells_298_to_300: [Checkbox; 3],
    pub(super) register_plugin:
        unsafe extern "C" fn(*mut OrtEnv, *const c_char, *const c_char) -> State,
    pub(super) unregister_plugin: unsafe extern "C" fn(*mut OrtEnv, *const c_char) -> State,
    pub(super) list_devices:
        unsafe extern "C" fn(*const OrtEnv, *mut *const *const OrtEpDevice, *mut usize) -> State,
    pub(super) append_device: unsafe extern "C" fn(
        *mut OrtSessionOptions,
        *mut OrtEnv,
        *const *const OrtEpDevice,
        usize,
        *const *const c_char,
        *const *const c_char,
        usize,
    ) -> State,
    _cells_305_to_311: [Checkbox; 7],
    pub(super) provider_name: unsafe extern "C" fn(*const OrtEpDevice) -> *const c_char,
    _cells_313: [Checkbox; 1],
    pub(super) device_metadata: unsafe extern "C" fn(*const OrtEpDevice) -> *const OrtKeyValuePairs,
    _cells_315_to_320: [Checkbox; 6],
    pub(super) memory_kind: unsafe extern "C" fn(*const OrtMemoryInfo) -> c_int,
    _cells_322_to_377: [Checkbox; 56],
    pub(super) data_tensor: unsafe extern "C" fn(*const OrtValue, *mut *const c_void) -> State,
    _cells_379_to_413: [Checkbox; 35],
    pub(super) form_type_tensor:
        unsafe extern "C" fn(*const OrtValue, *mut c_int, *mut *const i64, *mut usize) -> State,
}

// The indices of this list correspond to the assertions of the C checker.
macro_rules! positions {
    ($table:ty; $($data_field:ident = $item_position:literal),+ $(,)?) => {
        const _: () = {
            $(assert!(std::mem::offset_of!($table, $data_field) == $item_position * size_of::<Checkbox>());)+
        };
    };
}

positions!(ApiBase; get_api = 0, get_version = 1);
positions!(Api;
    code_error = 1,
    message_error = 2,
    turn_off_telemetry = 6,
    create_session = 8,
    execute = 9,
    create_options_session = 10,
    mode_execution = 13,
    optimization = 23,
    threads_intra_session = 24,
    threads_inter_session = 25,
    amount_entries = 30,
    amount_outputs = 31,
    create_options_execution = 39,
    request_cutoff = 46,
    create_tensor = 49,
    is_tensor = 50,
    create_memory_cpu = 69,
    release_environment = 92,
    release_state = 93,
    release_memory_cpu = 94,
    release_session = 95,
    release_value = 96,
    release_options_execution = 97,
    release_options_session = 100,
    create_environment = 119,
    disable_threads_dedicated = 120,
    create_options_threads = 121,
    release_options_threads = 122,
    configure_session = 130,
    threads_intra_global = 147,
    threads_inter_global = 148,
    control_wait_global = 149,
    memory_tensor = 194,
    device_memory = 225,
    metadata_value = 297,
    register_plugin = 301,
    unregister_plugin = 302,
    list_devices = 303,
    append_device = 304,
    provider_name = 312,
    device_metadata = 314,
    memory_kind = 321,
    data_tensor = 378,
    form_type_tensor = 414,
);
