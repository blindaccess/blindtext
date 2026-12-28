use std::ffi::c_void;
use std::ptr::{self, NonNull};
use std::rc::Rc;

use crate::mapping::{MODIFIERS_EFFECTIVE, MapInternal};
use crate::{CodeXkb, ErrorXkb, MAX_SYMBOLS_XKB, StateModifiersXkb, TranslationXkb};

const MODIFIERS_LOCKED: u32 = 4;
const GROUP_EFFECTIVE: u32 = 1 << 7;

/// XKB state exclusive to one thread, maintained with snapshots or with all the caller's keys. Does
/// not infer the session's active group.
pub struct StateXkb {
    pointer: NonNull<c_void>,
    mapping: Rc<MapInternal>,
}

impl StateXkb {
    pub(crate) fn new_item(
        mapping: Rc<MapInternal>,
        current_status: StateModifiersXkb,
    ) -> Result<Self, ErrorXkb> {
        mapping.validate_group(current_status.object_group)?;
        // SAFETY: the map keeps the context and the library during creation.
        let pointer = unsafe { (mapping.api().state_new)(mapping.pointer.as_ptr()) };
        let pointer = NonNull::new(pointer).ok_or(ErrorXkb::StateNoAvailable)?;
        let mut new_item = Self { pointer, mapping };
        new_item.synchronize(current_status)?;
        Ok(new_item)
    }

    /// Replaces all components from a state of the same map.
    ///
    /// # Errors
    /// Rejects nonexistent groups before modifying the previous state.
    pub fn synchronize(&mut self, current_status: StateModifiersXkb) -> Result<(), ErrorXkb> {
        self.mapping.validate_group(current_status.object_group)?;
        // SAFETY: exclusive C state; opaque masks supplied for its map. The effective wl_keyboard
        // group is applied as the locked group, with the other group components at zero.
        unsafe {
            (self.mapping.api().refresh_state)(
                self.pointer.as_ptr(),
                current_status.depressed,
                current_status.held,
                current_status.blocked_values,
                0,
                0,
                current_status.object_group,
            )
        };
        Ok(())
    }

    /// Applies one physical press or release, for a caller that sees every key.
    ///
    /// Presses and releases must be balanced, as libxkbcommon requires.
    pub fn move_key(&mut self, source_code: CodeXkb, pressed: bool) {
        // SAFETY: live exclusive state; a code without a definition changes nothing.
        unsafe {
            (self.mapping.api().update_key)(
                self.pointer.as_ptr(),
                source_code.input_value(),
                i32::from(pressed),
            )
        };
    }

    /// Mask of the modifiers that affect the next key.
    #[must_use]
    pub fn effective_modifiers(&self) -> u32 {
        self.serialize(MODIFIERS_EFFECTIVE)
    }

    /// Mask of the modifiers that stay after their key is released.
    #[must_use]
    pub fn locked_modifiers(&self) -> u32 {
        self.serialize(MODIFIERS_LOCKED)
    }

    /// The group that translates the next key.
    #[must_use]
    pub fn effective_group(&self) -> u32 {
        // SAFETY: live state; the query changes nothing.
        unsafe { (self.mapping.api().serialize_group)(self.pointer.as_ptr(), GROUP_EFFECTIVE) }
    }

    fn serialize(&self, components: u32) -> u32 {
        // SAFETY: live state; the query changes nothing.
        unsafe { (self.mapping.api().serialize_modifiers)(self.pointer.as_ptr(), components) }
    }

    /// Keeps up to 32 symbols; a defined key without symbols produces an empty list. Normalizes
    /// Caps for a single symbol also in libxkbcommon 1.7. For several symbols it keeps the
    /// library's response: its Caps transformation differs before 1.9.
    ///
    /// # Errors
    /// Distinguishes a code without definition, insufficient capacity, and an invalid C response.
    pub fn translate(&self, source_code: CodeXkb) -> Result<TranslationXkb, ErrorXkb> {
        let api = self.mapping.api();
        // SAFETY: map alive, name query without dereferencing the result.
        if unsafe { (api.key_label)(self.mapping.pointer.as_ptr(), source_code.input_value()) }
            .is_null()
        {
            return Err(ErrorXkb::CodeWithoutDefinition {
                source_code: source_code.input_value(),
            });
        }
        let mut origin_state = ptr::null();
        // SAFETY: state alive and output initialized; the symbols are borrowed from the state.
        let quantity = unsafe {
            (api.symbols_key)(
                self.pointer.as_ptr(),
                source_code.input_value(),
                &raw mut origin_state,
            )
        };
        // SAFETY: the borrow comes from this live state; it is copied before another C query.
        let mut symbols = unsafe { copy_symbols(origin_state, quantity) }?;
        if quantity == 1 {
            // SAFETY: same state and code; this query applies Caps also before 1.9.
            symbols[0] =
                unsafe { (api.symbol_unique)(self.pointer.as_ptr(), source_code.input_value()) };
        }
        // SAFETY: live state with the same code; no borrowed C pointer is retained.
        let character =
            unsafe { (api.character_key)(self.pointer.as_ptr(), source_code.input_value()) };
        Ok(TranslationXkb {
            symbols,
            quantity: usize::try_from(quantity)
                .map_err(|_| ErrorXkb::ResponseLibraryInvalidates)?,
            character: char::from_u32(character).filter(|_| character != 0),
        })
    }
}

impl Drop for StateXkb {
    fn drop(&mut self) {
        // SAFETY: the only C reference to the state; map, context and library are still alive.
        unsafe { (self.mapping.api().state_release)(self.pointer.as_ptr()) };
    }
}

/// # Safety
/// If count is positive, origin must refer to the symbols borrowed from a live XKB state.
unsafe fn copy_symbols(
    origin_state: *const u32,
    quantity: i32,
) -> Result<[u32; MAX_SYMBOLS_XKB], ErrorXkb> {
    let quantity = usize::try_from(quantity).map_err(|_| ErrorXkb::ResponseLibraryInvalidates)?;
    if quantity > MAX_SYMBOLS_XKB {
        return Err(ErrorXkb::TooManySymbols { quantity });
    }
    let mut symbols = [0; MAX_SYMBOLS_XKB];
    if quantity == 0 {
        return Ok(symbols);
    }
    if origin_state.is_null() || !origin_state.is_aligned() {
        return Err(ErrorXkb::ResponseLibraryInvalidates);
    }
    // SAFETY: the only caller receives this borrow from xkb_state_key_get_syms; count was validated
    // and there are no state changes or releases before copying its elements.
    let borrowed_values = unsafe { std::slice::from_raw_parts(origin_state, quantity) };
    symbols[..quantity].copy_from_slice(borrowed_values);
    Ok(symbols)
}
