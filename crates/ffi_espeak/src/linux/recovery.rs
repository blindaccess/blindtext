//! Reconstruction and health of the output, before recovering the user's settings.
use std::ptr;

use super::{CONTEXT, EngineEspeak, ErrorEspeak, SETTINGS_INITIAL, State, callback, inspect_state};

impl EngineEspeak {
    /// Reconstructs the output of the same cycle without changing locale or reinitializing the
    /// engine. Discards a complete sentinel with temporary initial settings; only after checking
    /// health are the confirmed settings reapplied, including zero volume. It does not publish the
    /// sentinel's PCM and may reserve in C, outside the fast path. The sample limit does not
    /// interrupt a blocked C nor certify audible sound.
    /// # Errors
    /// Returns the failed stage or `SaludRecuperacion`; do not reuse the partial engine.
    pub fn restore_output(&mut self) -> Result<(), ErrorEspeak> {
        if CONTEXT.with(|context| !context.get().is_null()) {
            return Err(ErrorEspeak::Reentry);
        }
        let api = self.current_status.api;
        prepare_output(&self.current_status)?;
        super::parameters::apply_parameters(api, &SETTINGS_INITIAL, "restablecer.parametro")?;
        check_frequency(self)?;
        super::health_pcm::validate_engine(self).map_err(ErrorEspeak::HealthRecovery)?;
        super::parameters::apply_parameters(api, &self.confirmed_values, "restablecer.parametro")
    }
}

fn prepare_output(state: &State) -> Result<(), ErrorEspeak> {
    let State {
        api,
        chunk_ms,
        voice,
        ..
    } = state;
    // SAFETY: caller keeps the exclusive engine outside synthesis/callback. No other cycle is
    // claimed nor Initialize/Terminate called during recovery.
    unsafe {
        inspect_state("restablecer.cancelar", (api.cancel)())?;
        #[cfg(test)]
        inspect_state(
            "restablecer.salida",
            super::FAILURE_OUTPUT.with(|failure| failure.replace(0)),
        )?;
        inspect_state(
            "restablecer.salida",
            (api.output_result)(1, *chunk_ms, ptr::null()),
        )?;
        (api.callback)(Some(callback));
        inspect_state("restablecer.voz", (api.voice)(voice.object_name().as_ptr()))?;
    }
    voice
        .verify_project(api)
        .map_err(ErrorEspeak::IdentityRecovery)?;
    Ok(())
}

fn check_frequency(engine: &EngineEspeak) -> Result<(), ErrorEspeak> {
    // SAFETY: output and voice configured in the same cycle, without active synthesis.
    let frequency = unsafe { (engine.current_status.api.frequency)() };
    if u32::try_from(frequency).ok() != Some(engine.current_status.frequency) {
        return Err(ErrorEspeak::Frequency(frequency));
    }
    Ok(())
}

#[cfg(test)]
pub(super) mod test_suite;
