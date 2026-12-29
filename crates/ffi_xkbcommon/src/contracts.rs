use std::num::NonZeroU32;

use thiserror::Error;

/// Fixed capacity of symbols for one translation, without silent truncation.
pub const MAX_SYMBOLS_XKB: usize = 32;

/// Code in XKB space; it is not an evdev code nor an unidentified D-Bus field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CodeXkb(u32);

impl CodeXkb {
    /// Validates XKB space; the key's existence is checked against each map.
    ///
    /// # Errors
    /// Rejects codes below eight and the reserved sentinel `u32::MAX`.
    pub fn new(input_value: u32) -> Result<Self, ErrorXkb> {
        if input_value < 8 || input_value == u32::MAX {
            return Err(ErrorXkb::CodeInvalid { input_value });
        }
        Ok(Self(input_value))
    }

    /// Converts only an evdev code; must not be applied to a D-Bus `KeyEvent`.
    ///
    /// # Errors
    /// Rejects the reserved zero code and values outside the keyboard evdev range.
    pub fn from_evdev(input_value: u16) -> Result<Self, ErrorXkb> {
        if !(1..=767).contains(&input_value) {
            return Err(ErrorXkb::CodeEvdevInvalid { input_value });
        }
        Ok(Self(u32::from(input_value) + 8))
    }

    #[must_use]
    pub const fn input_value(self) -> u32 {
        self.0
    }
}

/// Serialized state associated with the same map; modifiers are opaque.
///
/// `object_group` is the effective group, as in `wl_keyboard.modifiers`. Whoever receives the transport
/// guarantees its origin and validity; it is not inferred from keys.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StateModifiersXkb {
    pub depressed: u32,
    pub held: u32,
    pub blocked_values: u32,
    pub object_group: u32,
}

/// Encoding of the locks in this map. Absence or zero mapping produces `None`.
///
/// Does not verify compatibility with the mask of an external D-Bus monitor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MasksLockXkb {
    pub numeric: Option<NonZeroU32>,
    pub capital_letters: Option<NonZeroU32>,
}

/// Symbols of a key and direct character; does not run Compose sequences. Caps is normalized for a
/// single symbol; for several it depends on the library version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TranslationXkb {
    pub(crate) symbols: [u32; MAX_SYMBOLS_XKB],
    pub(crate) quantity: usize,
    pub(crate) character: Option<char>,
}

impl TranslationXkb {
    /// May be empty for a defined key that produces no symbols.
    #[must_use]
    pub fn symbols(&self) -> &[u32] {
        &self.symbols[..self.quantity]
    }

    #[must_use]
    pub const fn character(&self) -> Option<char> {
        self.character
    }
}

/// Typed failures for loading, preparation and translation; the texts are stable codes.
#[derive(Debug, Error)]
pub enum ErrorXkb {
    #[error("xkb.biblioteca_no_disponible")]
    LibraryCollection(#[source] libloading::Error),
    #[error("xkb.simbolo_abi_ausente: {object_name}")]
    SymbolAbi {
        object_name: &'static str,
        #[source]
        cause: libloading::Error,
    },
    #[error("xkb.texto_vacio")]
    TextEmpty,
    #[error("xkb.texto_demasiado_largo: {bytes}")]
    TextTooMuchLong { bytes: usize },
    #[error("xkb.texto_con_nul")]
    TextWithNul,
    #[error("xkb.contexto_no_disponible")]
    ContextNoAvailable,
    #[error("xkb.mapa_invalido")]
    MapInvalid,
    #[error("xkb.estado_no_disponible")]
    StateNoAvailable,
    #[error("xkb.grupo_invalido: {object_group}")]
    GroupInvalid { object_group: u32 },
    #[error("xkb.codigo_invalido: {input_value}")]
    CodeInvalid { input_value: u32 },
    #[error("xkb.codigo_evdev_invalido: {input_value}")]
    CodeEvdevInvalid { input_value: u16 },
    #[error("xkb.codigo_sin_definicion: {source_code}")]
    CodeWithoutDefinition { source_code: u32 },
    #[error("xkb.demasiados_simbolos: {quantity}")]
    TooManySymbols { quantity: usize },
    #[error("xkb.respuesta_biblioteca_invalida")]
    ResponseLibraryInvalidates,
    #[error("xkb.modificador_fuera_de_rango: {item_index}")]
    ModifierOutsideOfRange { item_index: u32 },
}
