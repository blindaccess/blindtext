//! Snapshot of the real voices, available only during preparation.
mod decoding;
mod faults;
mod types;

use std::ffi::c_char;
use std::ptr;
use std::sync::Arc;

use super::PreparationEspeak;
use super::api::{Api, SpeechC};
use decoding::{MAXIMUM_BYTES_TEXT, MAXIMUM_VOICES, book, languages, spoken_text};
pub use faults::{CodeErrorCatalogVoices, ErrorCatalogVoices, FieldCatalogVoices};
pub use types::{
    AgeSpeechEspeak, CatalogVoicesEspeak, GenderSpeechEspeak, LanguageSpeechEspeak,
    MatchLanguageEspeak, PriorityLanguageEspeak, SpeechEspeak,
};

impl PreparationEspeak {
    /// Copies the voices returned by `espeak_ListVoices(NULL)` the first time. The following
    /// queries share the Rust snapshot; there is no update. The data survives adopting and closing
    /// the engine. A new cycle requires another process. It does not include variants or MBROLA: it
    /// is the backend's NULL query policy. Keeps the backend's order and the repeated metadata,
    /// without disambiguating them. It may reserve memory and read C files: use outside the fast
    /// path. The `Vec` reserves are fallible; `Arc::new` can abort due to lack of memory. Limits:
    /// 350 entries with terminator, 1024 bytes per name/identifier with NUL, 32 languages and 300
    /// bytes of binary list per voice, including their terminators.
    ///
    /// # Errors
    /// Rejects null pointers, empty data, invalid UTF8, exceeded limits and failed Vec reserves.
    /// After failing it does not query C again. It offers no recovery from an incompatible ABI nor
    /// from internal failures that the C API does not report.
    pub fn catalog_voices(&mut self) -> Result<CatalogVoicesEspeak, ErrorCatalogVoices> {
        query_state(&mut self.catalog, || list_items(self.current_status.api))
    }
}

pub(super) enum StateCatalog {
    Pending,
    AvailableStatus(CatalogVoicesEspeak),
    Unsuccessful,
}

fn query_state(
    cache: &mut StateCatalog,
    provider: impl FnOnce() -> Result<CatalogVoicesEspeak, ErrorCatalogVoices>,
) -> Result<CatalogVoicesEspeak, ErrorCatalogVoices> {
    match cache {
        StateCatalog::AvailableStatus(catalog) => return Ok(catalog.clone()),
        StateCatalog::Unsuccessful => return Err(ErrorCatalogVoices::QueryPreviousFailed),
        StateCatalog::Pending => {}
    }
    // The copy failure also does not authorize repeating a call that invalidates global C memory.
    *cache = StateCatalog::Unsuccessful;
    let catalog = provider()?;
    *cache = StateCatalog::AvailableStatus(catalog.clone());
    Ok(catalog)
}

fn list_items(api: &Api) -> Result<CatalogVoicesEspeak, ErrorCatalogVoices> {
    // SAFETY: initialized preparation, exclusive loan and no adopted engine. The library keeps the
    // list/objects until another query or Terminate (voices.c 1.52.0). SetVoiceByName may query
    // internally beforehand; here no C pointer escapes.
    let listing = unsafe { (api.list_voices)(ptr::null_mut()) };
    if listing.is_null() {
        return Err(ErrorCatalogVoices::NullValue {
            data_field: FieldCatalogVoices::Voices,
        });
    }
    let mut voices = Vec::new();
    book(&mut voices, MAXIMUM_VOICES, FieldCatalogVoices::Voices)?;
    for item_index in 0..MAXIMUM_VOICES {
        // SAFETY: ListVoices delivers a valid list terminated in NULL. One entry is read each time
        // and it stops at NULL; the limit never replaces that C contract.
        let pointer = unsafe { *listing.add(item_index) };
        if pointer.is_null() {
            return complete(voices);
        }
        // SAFETY: each non-null entry points to a live espeak_VOICE of the declared ABI.
        let voice = copy_speech(unsafe { &*pointer })?;
        voices.push(voice);
    }
    Err(ErrorCatalogVoices::WithoutTermination {
        data_field: FieldCatalogVoices::Voices,
    })
}

fn copy_speech(voice: &SpeechC) -> Result<SpeechEspeak, ErrorCatalogVoices> {
    let object_name = copy_text(voice.object_name, FieldCatalogVoices::Name)?;
    let identifier = copy_text(voice.identifier, FieldCatalogVoices::Identifier)?;
    check_pointer(voice.languages, FieldCatalogVoices::Languages)?;
    // SAFETY: ListVoices guarantees priority/label pairs with NUL and one additional NUL. The
    // decoder stops there, within the live C contract and the byte cap.
    let languages = languages(unsafe { bytes_c(voice.languages) })?;
    Ok(SpeechEspeak {
        object_name,
        identifier,
        languages,
        gender: voice.gender.into(),
        age: voice.age.into(),
    })
}

fn copy_text(
    pointer: *const c_char,
    data_field: FieldCatalogVoices,
) -> Result<String, ErrorCatalogVoices> {
    check_pointer(pointer, data_field)?;
    // SAFETY: non-null C field of the live voice, NUL-terminated per the backend.
    spoken_text(
        &mut unsafe { bytes_c(pointer) },
        data_field,
        MAXIMUM_BYTES_TEXT,
    )
}

fn check_pointer(
    pointer: *const c_char,
    data_field: FieldCatalogVoices,
) -> Result<(), ErrorCatalogVoices> {
    if pointer.is_null() {
        return Err(ErrorCatalogVoices::NullValue { data_field });
    }
    Ok(())
}

/// The consumer must stop at the terminators of the C field and not keep the iterator.
unsafe fn bytes_c(pointer: *const c_char) -> impl Iterator<Item = u8> {
    let mut cursor = pointer.cast::<u8>();
    std::iter::from_fn(move || {
        // SAFETY: the caller guarantees live memory up to the terminator; a slice of maximum size
        // is not preloaded, since it could exceed the real C allocation.
        let byte = unsafe { *cursor };
        // SAFETY: the current byte is valid; one-past is valid and is not read after finishing.
        cursor = unsafe { cursor.add(1) };
        Some(byte)
    })
}

fn complete(voices: Vec<SpeechEspeak>) -> Result<CatalogVoicesEspeak, ErrorCatalogVoices> {
    if voices.is_empty() {
        return Err(ErrorCatalogVoices::Blank {
            data_field: FieldCatalogVoices::Voices,
        });
    }
    Ok(CatalogVoicesEspeak {
        voices: Arc::new(voices),
    })
}

#[cfg(test)]
mod test_suite;
