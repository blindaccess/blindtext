//! Explicit translation per generation, without discovery or session listening.
//!
//! The caller provides the map and the state, with a known source and generation. The token proves
//! validity within this instance; it does not authenticate the transport. D-Bus codes already
//! identified as XKB do not receive the evdev offset. Preparing or replacing may reserve memory;
//! translating and applying state do not reserve in Rust. Symbol capacity is that of the FFI
//! contract; C's internal reservations are not guaranteed and require measurement. The state keeps
//! the map on its thread.

use std::error::Error;
use std::fmt::{Display, Formatter};
use std::num::NonZeroU64;
use std::sync::Arc;

use ffi_xkbcommon::{
    CodeXkb, ErrorXkb, MapXkb, MasksLockXkb, StateModifiersXkb, StateXkb, TranslationXkb,
};

/// Sealed identity of a map installed in a translator instance.
///
/// Cloning keeps the identity. The number is only for diagnostics: two instances can publish the
/// same number, and their tokens remain different.
#[derive(Clone, Debug)]
pub struct GenerationDistribution {
    mark: Arc<MarkGeneration>,
}

#[derive(Debug)]
struct MarkGeneration {
    number: NonZeroU64,
}

impl GenerationDistribution {
    /// Local number for diagnostics; it is not used to check validity.
    #[must_use]
    pub fn number(&self) -> NonZeroU64 {
        self.mark.number
    }

    fn new_instance(number: NonZeroU64) -> Self {
        Self {
            mark: Arc::new(MarkGeneration { number }),
        }
    }
}

impl PartialEq for GenerationDistribution {
    fn eq(&self, another_item: &Self) -> bool {
        Arc::ptr_eq(&self.mark, &another_item.mark)
    }
}

impl Eq for GenerationDistribution {}

/// Failure of preparation, translation or validity, without partial mutation.
#[derive(Debug)]
pub enum ErrorDistribution {
    /// Failure kept with its typed cause from the XKB edge.
    Xkb(ErrorXkb),
    /// El token corresponde a otro mapa o a otra instancia del traductor.
    GenerationNoCurrent,
    /// Another number cannot be published without overflowing the local counter.
    GenerationsExhausted,
}

impl Display for ErrorDistribution {
    fn fmt(&self, value_format: &mut Formatter<'_>) -> std::fmt::Result {
        // Technical code; the interface texts belong to the `mensajes` crate.
        match self {
            Self::Xkb(error) => write!(value_format, "entrada.distribucion.xkb: {error}"),
            Self::GenerationNoCurrent => {
                write!(value_format, "entrada.distribucion.generacion_no_vigente")
            }
            Self::GenerationsExhausted => {
                write!(value_format, "entrada.distribucion.generaciones_agotadas")
            }
        }
    }
}

impl Error for ErrorDistribution {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Xkb(error) => Some(error),
            Self::GenerationNoCurrent | Self::GenerationsExhausted => None,
        }
    }
}

impl From<ErrorXkb> for ErrorDistribution {
    fn from(error: ErrorXkb) -> Self {
        Self::Xkb(error)
    }
}

/// Single-threaded engine that requires the generation for every operation on state.
///
/// It does not obtain the active map nor infer modifiers from keypresses. Its XKB state keeps the
/// library and the map; no C pointers are published.
pub struct TranslatorDistribution {
    current_status: StateXkb,
    masks: MasksLockXkb,
    generation: GenerationDistribution,
}

impl TranslatorDistribution {
    /// Prepares the map, state, masks and first generation outside the fast path.
    ///
    /// # Errors
    /// Propagates an invalid map, incompatible state, or an XKB library failure.
    pub fn new_item(
        spoken_text: &[u8],
        modifiers: StateModifiersXkb,
    ) -> Result<Self, ErrorDistribution> {
        Self::prepare(spoken_text, modifiers, NonZeroU64::MIN)
    }

    /// Clones the current token without reserving a new mark.
    #[must_use]
    pub fn generation(&self) -> GenerationDistribution {
        self.generation.clone()
    }

    /// Encodings of the current map; they do not prove equivalence with another transport.
    #[must_use]
    pub fn masks_lock(&self) -> MasksLockXkb {
        self.masks
    }

    /// Applies a complete snapshot of the map, whose generation the caller provides.
    ///
    /// # Errors
    /// Rejects foreign or old tokens and invalid groups, without changing the state.
    pub fn refresh_state(
        &mut self,
        generation: &GenerationDistribution,
        modifiers: StateModifiersXkb,
    ) -> Result<(), ErrorDistribution> {
        self.check_generation(generation)?;
        self.current_status.synchronize(modifiers)?;
        Ok(())
    }

    /// Translates a code already identified as XKB with the current generation.
    ///
    /// # Errors
    /// Rejects a foreign or old token, an absent code, or exceeded symbol capacity.
    pub fn translate(
        &self,
        generation: &GenerationDistribution,
        source_code: CodeXkb,
    ) -> Result<TranslationXkb, ErrorDistribution> {
        self.check_generation(generation)?;
        Ok(self.current_status.translate(source_code)?)
    }

    /// Builds the complete replacement before publishing its new generation.
    ///
    /// # Errors
    /// Any failure keeps the previous state, map, masks and token. An exhausted counter is rejected
    /// before any resources are built, and it never wraps back to one.
    pub fn replace_map(
        &mut self,
        spoken_text: &[u8],
        modifiers: StateModifiersXkb,
    ) -> Result<GenerationDistribution, ErrorDistribution> {
        let following = self
            .generation
            .number()
            .get()
            .checked_add(1)
            .and_then(NonZeroU64::new)
            .ok_or(ErrorDistribution::GenerationsExhausted)?;
        let replacement = Self::prepare(spoken_text, modifiers, following)?;
        *self = replacement;
        Ok(self.generation())
    }

    fn prepare(
        spoken_text: &[u8],
        modifiers: StateModifiersXkb,
        number: NonZeroU64,
    ) -> Result<Self, ErrorDistribution> {
        let mapping = MapXkb::from_text(spoken_text)?;
        let current_status = mapping.create_state(modifiers)?;
        let masks = mapping.masks_lock()?;
        let generation = GenerationDistribution::new_instance(number);
        Ok(Self {
            current_status,
            masks,
            generation,
        })
    }

    fn check_generation(
        &self,
        generation: &GenerationDistribution,
    ) -> Result<(), ErrorDistribution> {
        if self.generation != *generation {
            return Err(ErrorDistribution::GenerationNoCurrent);
        }
        Ok(())
    }
}

#[cfg(test)]
mod test_suite;
