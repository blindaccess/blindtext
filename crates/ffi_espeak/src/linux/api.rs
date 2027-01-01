//! Symbols and ABI layout of the official eSpeak NG 1.52.0 headers.
use std::ffi::{c_char, c_int, c_short, c_uint, c_void};

use libloading::Library;

use super::ErrorEspeak;

// Contract: https://github.com/espeak-ng/espeak-ng/blob/1.52.0/src/include/espeak-ng/speak_lib.h
// The internal fields are also declared to preserve offsets, size and alignment.
#[repr(C)]
pub(super) struct SpeechC {
    pub(super) object_name: *const c_char,
    pub(super) languages: *const c_char,
    pub(super) identifier: *const c_char,
    pub(super) gender: u8,
    pub(super) age: u8,
    _variant: u8,
    _internal: u8,
    _score: c_int,
    _reserved: *mut c_void,
}

type Callback = unsafe extern "C" fn(*mut c_short, c_int, *mut c_void) -> c_int;
pub(super) type Phonemes = unsafe extern "C" fn(*mut *const c_void, c_int, c_int) -> *const c_char;
// Extension of the Debian piper patch for eSpeak NG 1.52.0.
pub(super) type PhonemesWithTerminator =
    unsafe extern "C" fn(*mut *const c_void, c_int, c_int, *mut c_int) -> *const c_char;
type Character = unsafe extern "C" fn(libc::wchar_t) -> c_int;

pub(super) struct Api {
    _library: Library,
    pub(super) initialize_path: unsafe extern "C" fn(*const c_char),
    pub(super) initialize: unsafe extern "C" fn(*mut *mut c_void) -> c_int,
    pub(super) clear_context: unsafe extern "C" fn(*mut *mut c_void),
    pub(super) output_result: unsafe extern "C" fn(c_int, c_int, *const c_char) -> c_int,
    pub(super) callback: unsafe extern "C" fn(Option<Callback>),
    pub(super) frequency: unsafe extern "C" fn() -> c_int,
    pub(super) voice: unsafe extern "C" fn(*const c_char) -> c_int,
    pub(super) parameter: unsafe extern "C" fn(c_int, c_int, c_int) -> c_int,
    pub(super) parameter_current: unsafe extern "C" fn(c_int, c_int) -> c_int,
    pub(super) synthesize: unsafe extern "C" fn(
        *const c_void,
        usize,
        c_uint,
        c_int,
        c_uint,
        c_uint,
        *mut c_uint,
        *mut c_void,
    ) -> c_int,
    pub(super) key_button: unsafe extern "C" fn(*const c_char) -> c_int,
    pub(super) character: Option<Character>,
    pub(super) phonemes: Phonemes,
    pub(super) phonemes_with_terminator: Option<PhonemesWithTerminator>,
    pub(super) cancel: unsafe extern "C" fn() -> c_int,
    pub(super) speech_current: unsafe extern "C" fn() -> *const SpeechC,
    pub(super) list_voices: unsafe extern "C" fn(*mut SpeechC) -> *mut *const SpeechC,
    pub(super) complete: unsafe extern "C" fn() -> c_int,
}

/// Whether the installed library says where each clause ends, a function that Debian adds.
#[must_use]
pub fn separates_clauses() -> bool {
    const NAME: &[u8] = b"espeak_TextToPhonemesWithTerminator\0";
    // SAFETY: loading the system library only runs its own start, and the symbol is not called.
    unsafe {
        Library::new("libespeak-ng.so.1")
            .is_ok_and(|library| library.get::<PhonemesWithTerminator>(NAME).is_ok())
    }
}

impl Api {
    pub(super) fn load_data() -> Result<Self, ErrorEspeak> {
        // SAFETY: the system soname is loaded and each symbol uses the signature of the 1.52
        // headers.
        unsafe {
            let library = Library::new("libespeak-ng.so.1")?;
            macro_rules! symbol {
                ($object_name:literal) => {
                    *library.get(concat!($object_name, "\0").as_bytes())?
                };
            }
            Ok(Self {
                initialize_path: symbol!("espeak_ng_InitializePath"),
                initialize: symbol!("espeak_ng_Initialize"),
                clear_context: symbol!("espeak_ng_ClearErrorContext"),
                output_result: symbol!("espeak_ng_InitializeOutput"),
                callback: symbol!("espeak_SetSynthCallback"),
                frequency: symbol!("espeak_ng_GetSampleRate"),
                voice: symbol!("espeak_ng_SetVoiceByName"),
                parameter: symbol!("espeak_ng_SetParameter"),
                parameter_current: symbol!("espeak_GetParameter"),
                synthesize: symbol!("espeak_ng_Synthesize"),
                key_button: symbol!("espeak_ng_SpeakKeyName"),
                character: library
                    .get::<Character>(b"espeak_ng_SpeakCharacter\0")
                    .ok()
                    .map(|symbol| *symbol),
                phonemes: symbol!("espeak_TextToPhonemes"),
                phonemes_with_terminator: library
                    .get::<PhonemesWithTerminator>(b"espeak_TextToPhonemesWithTerminator\0")
                    .ok()
                    .map(|symbol| *symbol),
                cancel: symbol!("espeak_ng_Cancel"),
                speech_current: symbol!("espeak_GetCurrentVoice"),
                list_voices: symbol!("espeak_ListVoices"),
                complete: symbol!("espeak_ng_Terminate"),
                _library: library,
            })
        }
    }
}
