use std::ffi::{CStr, c_char, c_int, c_void};

use libloading::Library;

use crate::ErrorXkb;

type Pointer = *mut c_void;
type QueryMask = unsafe extern "C" fn(Pointer, *const c_char) -> u32;

/// Each signature matches the public ABI of xkbcommon.h, compatible with 1.7.
pub(crate) struct Api {
    pub(crate) context_new: unsafe extern "C" fn(u32) -> Pointer,
    pub(crate) context_release: unsafe extern "C" fn(Pointer),
    pub(crate) level_record: unsafe extern "C" fn(Pointer, c_int),
    pub(crate) map_new: unsafe extern "C" fn(Pointer, *const c_char, usize, u32, u32) -> Pointer,
    pub(crate) map_release: unsafe extern "C" fn(Pointer),
    pub(crate) number_groups: unsafe extern "C" fn(Pointer) -> u32,
    pub(crate) key_label: unsafe extern "C" fn(Pointer, u32) -> *const c_char,
    pub(crate) index_modifier: unsafe extern "C" fn(Pointer, *const c_char) -> u32,
    pub(crate) mask_modifier: Option<QueryMask>,
    pub(crate) state_new: unsafe extern "C" fn(Pointer) -> Pointer,
    pub(crate) state_release: unsafe extern "C" fn(Pointer),
    pub(crate) refresh_state: unsafe extern "C" fn(Pointer, u32, u32, u32, u32, u32, u32) -> u32,
    pub(crate) update_key: unsafe extern "C" fn(Pointer, u32, c_int) -> u32,
    pub(crate) serialize_modifiers: unsafe extern "C" fn(Pointer, u32) -> u32,
    pub(crate) serialize_group: unsafe extern "C" fn(Pointer, u32) -> u32,
    pub(crate) symbols_key: unsafe extern "C" fn(Pointer, u32, *mut *const u32) -> c_int,
    pub(crate) symbol_unique: unsafe extern "C" fn(Pointer, u32) -> u32,
    pub(crate) character_key: unsafe extern "C" fn(Pointer, u32) -> u32,
    _library: Library,
}

impl Api {
    pub(crate) fn load_data() -> Result<Self, ErrorXkb> {
        // SAFETY: the system soname is loaded; the declared signatures are those of its C ABI.
        let library =
            unsafe { Library::new("libxkbcommon.so.0") }.map_err(ErrorXkb::LibraryCollection)?;
        macro_rules! symbol {
            ($object_name:literal) => {
                // SAFETY: each field fixes T to the ABI signature of the requested literal symbol.
                unsafe {
                    load_symbol(
                        &library,
                        concat!($object_name, "\0").as_bytes(),
                        $object_name,
                    )?
                }
            };
        }
        Ok(Self {
            context_new: symbol!("xkb_context_new"),
            context_release: symbol!("xkb_context_unref"),
            level_record: symbol!("xkb_context_set_log_level"),
            map_new: symbol!("xkb_keymap_new_from_buffer"),
            map_release: symbol!("xkb_keymap_unref"),
            number_groups: symbol!("xkb_keymap_num_layouts"),
            key_label: symbol!("xkb_keymap_key_get_name"),
            index_modifier: symbol!("xkb_keymap_mod_get_index"),
            mask_modifier: load_mask_optional(&library),
            state_new: symbol!("xkb_state_new"),
            state_release: symbol!("xkb_state_unref"),
            refresh_state: symbol!("xkb_state_update_mask"),
            update_key: symbol!("xkb_state_update_key"),
            serialize_modifiers: symbol!("xkb_state_serialize_mods"),
            serialize_group: symbol!("xkb_state_serialize_layout"),
            symbols_key: symbol!("xkb_state_key_get_syms"),
            symbol_unique: symbol!("xkb_state_key_get_one_sym"),
            character_key: symbol!("xkb_state_key_get_utf32"),
            _library: library,
        })
    }
}

/// # Safety
/// `T` must be the ABI signature of the C symbol indicated by both names.
unsafe fn load_symbol<T: Copy>(
    library: &Library,
    name_c: &[u8],
    object_name: &'static str,
) -> Result<T, ErrorXkb> {
    // SAFETY: the only callers fix T to the ABI signature of the indicated literal symbol.
    unsafe { library.get::<T>(name_c) }
        .map(|symbol| *symbol)
        .map_err(|cause| ErrorXkb::SymbolAbi { object_name, cause })
}

fn load_mask_optional(library: &Library) -> Option<QueryMask> {
    let object_name: &CStr = c"xkb_keymap_mod_get_mask";
    // SAFETY: public signature added in 1.10; its absence enables the 1.7–1.9 path.
    unsafe { library.get::<QueryMask>(object_name.to_bytes_with_nul()) }
        .ok()
        .map(|symbol| *symbol)
}
