use std::ffi::{c_char, c_int, c_short, c_uint, c_void};
use std::ptr;

use libloading::os::unix::{Library, RTLD_LOCAL, RTLD_NOW};

const LIBRARY_SCONS: &str = "libRHVoice.so.5";
const LIBRARY_CMAKE: &str = "libRHVoice.so.1";

pub(super) type Engine = *mut c_void;
pub(super) type MessageText = *mut c_void;
pub(super) type Frequency = extern "C" fn(c_int, *mut c_void) -> c_int;
pub(super) type Audio = extern "C" fn(*const c_short, c_uint, *mut c_void) -> c_int;
type EventValue = extern "C" fn(c_uint, c_uint, *mut c_void) -> c_int;
type StringValue = extern "C" fn(*const c_char, *mut c_void) -> c_int;

#[repr(C)]
pub(super) struct Notifications {
    pub frequency: Frequency,
    pub audio: Audio,
    mark: Option<StringValue>,
    start_word: Option<EventValue>,
    end_word: Option<EventValue>,
    start_phrase: Option<EventValue>,
    end_phrase: Option<EventValue>,
    file_item: Option<StringValue>,
    end_point: Option<extern "C" fn(*mut c_void)>,
}

impl Notifications {
    pub fn new_entries(frequency: Frequency, audio: Audio) -> Self {
        Self {
            frequency,
            audio,
            mark: None,
            start_word: None,
            end_word: None,
            start_phrase: None,
            end_phrase: None,
            file_item: None,
            end_point: None,
        }
    }
}

#[repr(C)]
pub(super) struct Start {
    pub project_data: *const c_char,
    pub configuration: *const c_char,
    pub resources: *const *const c_char,
    pub alerts: Notifications,
    pub options: c_uint,
}

#[repr(C)]
pub(super) struct Parameters {
    user_profile: *const c_char,
    speed_absolute: f64,
    tone_absolute: f64,
    volume_absolute: f64,
    speed_relative: f64,
    tone_relative: f64,
    volume_relative: f64,
    score: c_int,
    list_score: *const c_char,
    capital_letters: c_int,
    options: c_int,
}

impl Parameters {
    pub fn mateo(speed_relative: f64) -> Self {
        Self {
            user_profile: c"Mateo".as_ptr(),
            speed_absolute: 0.0,
            tone_absolute: 0.0,
            volume_absolute: 0.0,
            speed_relative,
            tone_relative: 1.0,
            volume_relative: 1.0,
            score: 0,
            list_score: ptr::null(),
            capital_letters: 0,
            options: 0,
        }
    }
}

pub(super) struct Api {
    pub create_engine: unsafe extern "C" fn(*const Start) -> Engine,
    pub destroy_engine: unsafe extern "C" fn(Engine),
    pub amount_profiles: unsafe extern "C" fn(Engine) -> c_uint,
    pub profiles: unsafe extern "C" fn(Engine) -> *const *const c_char,
    pub create_message: unsafe extern "C" fn(
        Engine,
        *const c_char,
        c_uint,
        c_int,
        *const Parameters,
        *mut c_void,
    ) -> MessageText,
    pub speak: unsafe extern "C" fn(MessageText) -> c_int,
    pub destroy_message: unsafe extern "C" fn(MessageText),
    _library: Library,
}

impl Api {
    pub fn load_data() -> Result<Self, libloading::Error> {
        // SAFETY: opens the installed soname with the ABI of RHVoice.h, without exporting symbols.
        let library = unsafe {
            Library::open(Some(LIBRARY_SCONS), RTLD_NOW | RTLD_LOCAL)
                .or_else(|_| Library::open(Some(LIBRARY_CMAKE), RTLD_NOW | RTLD_LOCAL))?
        };
        // SAFETY: names and signatures are those of RHVoice.h. The library stays in Api.
        unsafe {
            Ok(Self {
                create_engine: *library.get(b"RHVoice_new_tts_engine\0")?,
                destroy_engine: *library.get(b"RHVoice_delete_tts_engine\0")?,
                amount_profiles: *library.get(b"RHVoice_get_number_of_voice_profiles\0")?,
                profiles: *library.get(b"RHVoice_get_voice_profiles\0")?,
                create_message: *library.get(b"RHVoice_new_message\0")?,
                speak: *library.get(b"RHVoice_speak\0")?,
                destroy_message: *library.get(b"RHVoice_delete_message\0")?,
                _library: library,
            })
        }
    }
}
