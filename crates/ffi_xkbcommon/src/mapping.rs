use std::ffi::{CStr, c_void};
use std::num::NonZeroU32;
use std::ptr::NonNull;
use std::rc::Rc;

use crate::api::Api;
use crate::{ErrorXkb, MasksLockXkb, StateModifiersXkb, StateXkb};

const MAX_BYTES_MAP: usize = 1024 * 1024;
const WITHOUT_PATHS_NOR_NAMES_ENVIRONMENT: u32 = 3;
const FORMAT_TEXT_V1: u32 = 1;
pub(crate) const MODIFIERS_EFFECTIVE: u32 = 8;
const LEVEL_RECORD_CRITICAL: i32 = 10;

struct Context {
    pointer: NonNull<c_void>,
    api: Api,
}

impl Context {
    fn new_item() -> Result<Self, ErrorXkb> {
        let api = Api::load_data()?;
        // SAFETY: library function alive; flags NO_DEFAULT_INCLUDES | NO_ENVIRONMENT_NAMES.
        let pointer = unsafe { (api.context_new)(WITHOUT_PATHS_NOR_NAMES_ENVIRONMENT) };
        let pointer = NonNull::new(pointer).ok_or(ErrorXkb::ContextNoAvailable)?;
        // SAFETY: valid context and documented CRITICAL level; omits map syntax errors.
        unsafe { (api.level_record)(pointer.as_ptr(), LEVEL_RECORD_CRITICAL) };
        Ok(Self { pointer, api })
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: unique C reference of the context; its library remains alive in self.api.
        unsafe { (self.api.context_release)(self.pointer.as_ptr()) };
    }
}

pub(crate) struct MapInternal {
    pub(crate) pointer: NonNull<c_void>,
    context: Context,
}

impl MapInternal {
    pub(crate) fn api(&self) -> &Api {
        &self.context.api
    }

    pub(crate) fn validate_group(&self, object_group: u32) -> Result<(), ErrorXkb> {
        // SAFETY: the map keeps its context and library; queries without mutation.
        let quantity = unsafe { (self.api().number_groups)(self.pointer.as_ptr()) };
        if object_group >= quantity {
            return Err(ErrorXkb::GroupInvalid { object_group });
        }
        Ok(())
    }

    fn mask(&self, object_name: &CStr) -> Result<Option<NonZeroU32>, ErrorXkb> {
        if let Some(query_state) = self.api().mask_modifier {
            // SAFETY: the map and the C name are alive; optional signature validated at load.
            let mask = unsafe { query_state(self.pointer.as_ptr(), object_name.as_ptr()) };
            return Ok(NonZeroU32::new(mask));
        }
        self.mask_previous_to_1_10(object_name)
    }

    fn mask_previous_to_1_10(&self, object_name: &CStr) -> Result<Option<NonZeroU32>, ErrorXkb> {
        let api = self.api();
        // SAFETY: map and C name valid; the library stays alive in the context.
        let item_index =
            unsafe { (api.index_modifier)(self.pointer.as_ptr(), object_name.as_ptr()) };
        if item_index == u32::MAX {
            return Ok(None);
        }
        let bit_virtual = 1_u32
            .checked_shl(item_index)
            .ok_or(ErrorXkb::ModifierOutsideOfRange { item_index })?;
        let current_status = StateTemporary::new_item(self)?;
        // SAFETY: temporary state exclusive. The virtual one is resolved in versions <=1.9:
        // https://xkbcommon.org/doc/current/faq.html#faq-how-to-get-the-virtual-modifier-encoding
        unsafe { (api.refresh_state)(current_status.pointer.as_ptr(), bit_virtual, 0, 0, 0, 0, 0) };
        // SAFETY: temporary state alive. In 1.7 EFFECTIVE also keeps the virtual bit; only the real
        // modifiers identified by their names are kept below.
        let mask = unsafe {
            (api.serialize_modifiers)(current_status.pointer.as_ptr(), MODIFIERS_EFFECTIVE)
        };
        let actual_values = self.modifiers_real_previous_to_1_10()?;
        Ok(NonZeroU32::new(mask & actual_values))
    }

    fn modifiers_real_previous_to_1_10(&self) -> Result<u32, ErrorXkb> {
        // Only the legacy path uses indices as bits. These are the real modifiers of 1.7–1.9:
        // https://github.com/xkbcommon/libxkbcommon/blob/xkbcommon-1.7.0/src/keymap-priv.c
        let names = [
            c"Shift", c"Lock", c"Control", c"Mod1", c"Mod2", c"Mod3", c"Mod4", c"Mod5",
        ];
        let mut actual_values = 0;
        for object_name in names {
            // SAFETY: the map and each C name are alive; the library keeps its ABI.
            let item_index =
                unsafe { (self.api().index_modifier)(self.pointer.as_ptr(), object_name.as_ptr()) };
            if item_index == u32::MAX {
                continue;
            }
            actual_values |= 1_u32
                .checked_shl(item_index)
                .ok_or(ErrorXkb::ModifierOutsideOfRange { item_index })?;
        }
        Ok(actual_values)
    }
}

impl Drop for MapInternal {
    fn drop(&mut self) {
        // SAFETY: last Rust reference to the map, with no pending states; context still alive.
        unsafe { (self.api().map_release)(self.pointer.as_ptr()) };
    }
}

struct StateTemporary<'a> {
    pointer: NonNull<c_void>,
    mapping: &'a MapInternal,
}

impl<'a> StateTemporary<'a> {
    fn new_item(mapping: &'a MapInternal) -> Result<Self, ErrorXkb> {
        // SAFETY: the map keeps the library and context during the borrow.
        let pointer = unsafe { (mapping.api().state_new)(mapping.pointer.as_ptr()) };
        let pointer = NonNull::new(pointer).ok_or(ErrorXkb::StateNoAvailable)?;
        Ok(Self { pointer, mapping })
    }
}

impl Drop for StateTemporary<'_> {
    fn drop(&mut self) {
        // SAFETY: state exclusive to the borrow; map and library live until Drop finishes.
        unsafe { (self.mapping.api().state_release)(self.pointer.as_ptr()) };
    }
}

/// Compiled map, confined to its thread via `Rc`; does not discover the active session.
pub struct MapXkb {
    internal: Rc<MapInternal>,
}

impl MapXkb {
    /// Compiles self-contained XKB v1 text, without default include paths.
    ///
    /// # Errors
    /// Rejects empty, NUL, more than 1 MiB, incompatible library and a map that does not compile.
    pub fn from_text(spoken_text: &[u8]) -> Result<Self, ErrorXkb> {
        validate_text(spoken_text)?;
        let context = Context::new_item()?;
        // SAFETY: text borrowed valid for text.len(); the library copies the compiled map.
        let pointer = unsafe {
            (context.api.map_new)(
                context.pointer.as_ptr(),
                spoken_text.as_ptr().cast(),
                spoken_text.len(),
                FORMAT_TEXT_V1,
                0,
            )
        };
        let pointer = NonNull::new(pointer).ok_or(ErrorXkb::MapInvalid)?;
        Ok(Self {
            internal: Rc::new(MapInternal { pointer, context }),
        })
    }

    /// Prepares an exclusive state with an explicit snapshot of the same map.
    ///
    /// # Errors
    /// Rejects nonexistent groups and failures in creating the C state.
    pub fn create_state(&self, current_status: StateModifiersXkb) -> Result<StateXkb, ErrorXkb> {
        StateXkb::new_item(Rc::clone(&self.internal), current_status)
    }

    /// Queries the map's encodings, without assuming Mod2 or D-Bus compatibility. In libraries
    /// prior to 1.10 it keeps only the encoding of real modifiers.
    ///
    /// # Errors
    /// Creation of the temporary state required by libraries before 1.10 may fail.
    pub fn masks_lock(&self) -> Result<MasksLockXkb, ErrorXkb> {
        Ok(MasksLockXkb {
            numeric: self.internal.mask(c"NumLock")?,
            capital_letters: self.internal.mask(c"Lock")?,
        })
    }
}

fn validate_text(spoken_text: &[u8]) -> Result<(), ErrorXkb> {
    if spoken_text.is_empty() {
        return Err(ErrorXkb::TextEmpty);
    }
    if spoken_text.len() > MAX_BYTES_MAP {
        return Err(ErrorXkb::TextTooMuchLong {
            bytes: spoken_text.len(),
        });
    }
    if spoken_text.contains(&0) {
        return Err(ErrorXkb::TextWithNul);
    }
    Ok(())
}
