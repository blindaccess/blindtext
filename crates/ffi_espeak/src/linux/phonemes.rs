//! Synchronous phonemization with an output area provided by the caller.
use std::ffi::{CStr, c_char, c_int, c_void};
use std::ops::ControlFlow;

use super::api::{Phonemes, PhonemesWithTerminator};
use super::{CONTEXT, EngineEspeak, ErrorEspeak};

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite;

/// Raw clause of the engine. The IPA text lives in the caller's area during the receiver.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClauseEspeak<'a> {
    pub ipa: &'a str,
    pub terminator: i32,
}

#[derive(Clone, Copy)]
enum Conversion {
    WithSeparators(Phonemes),
    WithTerminator(PhonemesWithTerminator),
}

struct ResponseC {
    phonemes: *const c_char,
    cursor: *const c_void,
    terminator: c_int,
}

impl EngineEspeak {
    /// converts clauses to utf8 ipa with underscores between phonemes and spaces between clauses.
    /// admits up to 4096 bytes of utf8 text, not counting the nul. returns bytes without final nul.
    /// the destination may contain partial data on error and must be discarded in that case.
    /// `continuar` is checked before and after each c call and during the copy; it does not
    /// interrupt a c call in progress. do not use in the real-time path: espeak may reserve memory.
    /// do not call espeak from `continuar`. espeak may return an empty string both when there are
    /// no phonemes and when a reserve fails.
    ///
    /// # Errors
    /// rejects invalid input, insufficient capacity, cancellation, reentry and invalid reply.
    pub fn phonemize(
        &mut self,
        spoken_text: &CStr,
        destination: &mut [u8],
        keep_going: impl FnMut() -> bool,
    ) -> Result<usize, ErrorEspeak> {
        let conversion = Conversion::WithSeparators(self.current_status.api.phonemes);
        let mut written_items = 0;
        let _ = traverse(spoken_text, conversion, keep_going, |response, sondear| {
            // SAFETY: walking keeps the engine and the C string until the copy ends.
            unsafe { copy_phonemes(response.phonemes, destination, &mut written_items, sondear) }?;
            Ok(ControlFlow::<()>::Continue(()))
        })?;
        validate_ipa(&destination[..written_items])?;
        Ok(written_items)
    }

    /// Delivers the UTF-8 IPA without a separator between phonemes and the raw terminator of each
    /// clause, even if its IPA is empty. The input text admits up to 4096 bytes without the NUL.
    /// Each clause must fit in `area`, which is reused when advancing. The receiver may return
    /// `Break` with its own result. A later error keeps the previous deliveries. The two Rust
    /// functions run on the engine thread and must avoid eSpeak calls. Cancellation is checked
    /// between C calls and during the copy. C may reserve memory.
    ///
    /// # Errors
    /// Returns `TerminadorNoDisponible` if the extension is missing, also with empty input. Rejects
    /// reentry, invalid text, cancellation, lack of space and invalid C replies.
    pub fn phonemize_clauses<B>(
        &mut self,
        spoken_text: &CStr,
        area: &mut [u8],
        keep_going: impl FnMut() -> bool,
        receive: impl FnMut(ClauseEspeak<'_>) -> ControlFlow<B>,
    ) -> Result<ControlFlow<B>, ErrorEspeak> {
        deliver_clauses(
            self.current_status.api.phonemes_with_terminator,
            spoken_text,
            area,
            keep_going,
            receive,
        )
    }
}

fn deliver_clauses<B>(
    function: Option<PhonemesWithTerminator>,
    spoken_text: &CStr,
    area: &mut [u8],
    keep_going: impl FnMut() -> bool,
    mut receive: impl FnMut(ClauseEspeak<'_>) -> ControlFlow<B>,
) -> Result<ControlFlow<B>, ErrorEspeak> {
    let conversion =
        Conversion::WithTerminator(function.ok_or(ErrorEspeak::TerminatorNoAvailable)?);
    traverse(spoken_text, conversion, keep_going, |response, sondear| {
        let mut written_items = 0;
        // SAFETY: the reply remains current and is copied before invoking the receiver.
        unsafe { copy_phonemes(response.phonemes, area, &mut written_items, sondear) }?;
        Ok(receive(ClauseEspeak {
            ipa: validate_ipa(&area[..written_items])?,
            terminator: response.terminator,
        }))
    })
}

impl Conversion {
    fn transform(
        self,
        spoken_text: &CStr,
        keep_going: &mut impl FnMut() -> bool,
    ) -> Result<ResponseC, ErrorEspeak> {
        check_cancellation(keep_going)?;
        check_reentry()?;
        let mut cursor = spoken_text.as_ptr().cast();
        let mut terminator = 0;
        // SAFETY: walking only requests positions up to and including the NUL. The voice is
        // selected, the engine is exclusive and both functions update local variables.
        let phonemes = unsafe {
            match self {
                Self::WithSeparators(function) => {
                    function(&raw mut cursor, 1, 2 | c_int::from(b'_') << 8)
                }
                Self::WithTerminator(function) => {
                    function(&raw mut cursor, 1, 2, &raw mut terminator)
                }
            }
        };
        check_cancellation(keep_going)?;
        Ok(ResponseC {
            phonemes,
            cursor,
            terminator,
        })
    }
}

fn traverse<B, F: FnMut() -> bool>(
    spoken_text: &CStr,
    conversion: Conversion,
    mut keep_going: F,
    mut receive: impl FnMut(ResponseC, &mut F) -> Result<ControlFlow<B>, ErrorEspeak>,
) -> Result<ControlFlow<B>, ErrorEspeak> {
    let input_entry = validate_text(spoken_text)?;
    check_reentry()?;
    check_cancellation(&mut keep_going)?;
    // Each non-null cursor advances at least one byte and at most reaches the NUL.
    let mut item_position = (!input_entry.is_empty()).then_some(0);
    while let Some(current_item) = item_position {
        let response = conversion.transform(&spoken_text[current_item..], &mut keep_going)?;
        item_position = response.following(input_entry, current_item)?;
        if let ControlFlow::Break(input_value) = receive(response, &mut keep_going)? {
            return Ok(ControlFlow::Break(input_value));
        }
    }
    Ok(ControlFlow::Continue(()))
}

impl ResponseC {
    fn following(
        &self,
        input_entry: &str,
        item_position: usize,
    ) -> Result<Option<usize>, ErrorEspeak> {
        if self.phonemes.is_null() {
            return Err(ErrorEspeak::PhonemesInvalid);
        }
        if self.cursor.is_null() {
            return Ok(None);
        }
        let base = input_entry.as_ptr() as usize;
        let new_instance = validate_progress(
            base,
            base + input_entry.len(),
            item_position,
            self.cursor as usize,
        )?;
        if !input_entry.is_char_boundary(new_instance) {
            return Err(ErrorEspeak::PhonemesInvalid);
        }
        Ok(Some(new_instance))
    }
}

fn validate_text(spoken_text: &CStr) -> Result<&str, ErrorEspeak> {
    if spoken_text.to_bytes().len() > 4096 {
        return Err(ErrorEspeak::TextPhonemesInvalid);
    }
    spoken_text
        .to_str()
        .map_err(|_| ErrorEspeak::TextPhonemesInvalid)
}

fn check_reentry() -> Result<(), ErrorEspeak> {
    if CONTEXT.with(|c| c.get().is_null()) {
        Ok(())
    } else {
        Err(ErrorEspeak::Reentry)
    }
}

fn check_cancellation(keep_going: &mut impl FnMut() -> bool) -> Result<(), ErrorEspeak> {
    if keep_going() {
        Ok(())
    } else {
        Err(ErrorEspeak::PhonemizationCancelled)
    }
}

fn validate_ipa(bytes: &[u8]) -> Result<&str, ErrorEspeak> {
    std::str::from_utf8(bytes).map_err(|_| ErrorEspeak::PhonemesInvalid)
}

// the integers are only compared: a foreign address is never converted into a pointer.
fn validate_progress(
    base: usize,
    end_point: usize,
    previous: usize,
    following: usize,
) -> Result<usize, ErrorEspeak> {
    let item_position = following
        .checked_sub(base)
        .ok_or(ErrorEspeak::PhonemesInvalid)?;
    if following > end_point || item_position <= previous {
        return Err(ErrorEspeak::PhonemesInvalid);
    }
    Ok(item_position)
}

fn add_byte(
    destination: &mut [u8],
    written_items: &mut usize,
    byte: u8,
) -> Result<(), ErrorEspeak> {
    let grid_cell = destination
        .get_mut(*written_items)
        .ok_or(ErrorEspeak::DestinationPhonemesInsufficient)?;
    *grid_cell = byte;
    *written_items += 1;
    Ok(())
}

unsafe fn copy_phonemes(
    origin_state: *const c_char,
    destination: &mut [u8],
    written_items: &mut usize,
    keep_going: &mut impl FnMut() -> bool,
) -> Result<(), ErrorEspeak> {
    let mut item_index = 0_usize;
    loop {
        if item_index.is_multiple_of(64) {
            check_cancellation(keep_going)?;
        }
        // SAFETY: the caller's contract guarantees a valid C string up to the nul; one byte at a
        // time is read and reading stops upon finding it.
        let byte = unsafe { *origin_state.cast::<u8>().add(item_index) };
        if byte == 0 {
            return Ok(());
        }
        if item_index == 0 && *written_items != 0 {
            add_byte(destination, written_items, b' ')?;
        }
        add_byte(destination, written_items, byte)?;
        item_index += 1;
    }
}
