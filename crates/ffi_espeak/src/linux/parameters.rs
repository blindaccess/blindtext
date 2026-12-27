//! Validated adjustments and reading of parameters observed in eSpeak.
use std::ffi::c_int;

use super::{Api, CONTEXT, EngineEspeak, ErrorEspeak, PreparationEspeak};

/// validated adjustment without c calls; its private fields keep the ffi ranges.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingEspeak {
    pub(super) parameter: ParameterEspeak,
    pub(super) input_value: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ParameterEspeak {
    Speed,
    Tone,
    Volume,
}

// the same values are applied and verified when preparing, before caching them.
pub(super) const SETTINGS_INITIAL: [SettingEspeak; 3] = [
    SettingEspeak {
        parameter: ParameterEspeak::Speed,
        input_value: 175,
    },
    SettingEspeak {
        parameter: ParameterEspeak::Tone,
        input_value: 50,
    },
    SettingEspeak {
        parameter: ParameterEspeak::Volume,
        input_value: 100,
    },
];

impl ParameterEspeak {
    pub(super) fn limits(self) -> (&'static str, c_int, i32, i32) {
        match self {
            Self::Speed => ("velocidad", 1, 80, 450),
            Self::Tone => ("tono", 3, 0, 100),
            Self::Volume => ("volumen", 2, 0, 200),
        }
    }
}

impl SettingEspeak {
    /// # Errors
    /// returns the parameter error if the value is outside the supported range.
    pub fn speed(input_value: i32) -> Result<Self, ErrorEspeak> {
        Self::new_item(ParameterEspeak::Speed, input_value)
    }

    /// # Errors
    /// returns the parameter error if the value is outside the supported range.
    pub fn tone(input_value: i32) -> Result<Self, ErrorEspeak> {
        Self::new_item(ParameterEspeak::Tone, input_value)
    }

    /// # Errors
    /// returns the parameter error if the value is outside the supported range.
    pub fn volume(input_value: i32) -> Result<Self, ErrorEspeak> {
        Self::new_item(ParameterEspeak::Volume, input_value)
    }

    pub(super) fn new_item(
        parameter: ParameterEspeak,
        input_value: i32,
    ) -> Result<Self, ErrorEspeak> {
        let (object_name, _, minimum, greatest) = parameter.limits();
        if !(minimum..=greatest).contains(&input_value) {
            return Err(ErrorEspeak::Parameter {
                parameter: object_name,
                input_value,
            });
        }
        Ok(Self {
            parameter,
            input_value,
        })
    }
}

/// Values observed in C, distinct from the validated and confirmed adjustments. One snapshot per
/// value is kept after changes and after closing the engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParametersCurrentEspeak {
    speed: i32,
    tone: i32,
    volume: i32,
}

impl ParametersCurrentEspeak {
    #[must_use]
    pub fn speed(&self) -> i32 {
        self.speed
    }

    #[must_use]
    pub fn tone(&self) -> i32 {
        self.tone
    }

    #[must_use]
    pub fn volume(&self) -> i32 {
        self.volume
    }
}

/// Queries real values between syntheses, on the thread that owns the engine. Do not reuse the
/// partial engine after a fatal recovery error.
/// # Errors
/// Returns `Reentrada` if called during a callback.
pub fn query_parameters(engine: &mut EngineEspeak) -> Result<ParametersCurrentEspeak, ErrorEspeak> {
    query_state(engine.current_status.api)
}

/// Queries real values of the preparation, outside a callback.
/// # Errors
/// Returns `Reentrada` if called during a callback.
pub fn query_parameters_preparation(
    preparation: &mut PreparationEspeak,
) -> Result<ParametersCurrentEspeak, ErrorEspeak> {
    query_state(preparation.current_status.api)
}

fn query_state(api: &Api) -> Result<ParametersCurrentEspeak, ErrorEspeak> {
    if CONTEXT.with(|context| !context.get().is_null()) {
        return Err(ErrorEspeak::Reentry);
    }
    let read_from = |parameter: ParameterEspeak| {
        let (_, identifier, _, _) = parameter.limits();
        // SAFETY: the exclusive owner queries outside synthesis and callback.
        unsafe { (api.parameter_current)(identifier, 1) }
    };
    Ok(ParametersCurrentEspeak {
        speed: read_from(ParameterEspeak::Speed),
        tone: read_from(ParameterEspeak::Tone),
        volume: read_from(ParameterEspeak::Volume),
    })
}

pub(super) fn apply_parameters(
    api: &Api,
    settings: &[SettingEspeak; 3],
    operation: &'static str,
) -> Result<(), ErrorEspeak> {
    for setting in settings {
        let (_, parameter, _, _) = setting.parameter.limits();
        // SAFETY: exclusive owner outside synthesis; previously validated adjustments.
        super::inspect_state(operation, unsafe {
            (api.parameter)(parameter, setting.input_value, 0)
        })?;
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::*;

    #[test]
    fn reentry_rejects_query_before_reading_c() {
        let api = Api::load_data().unwrap();
        let outcome = CONTEXT.with(|context| {
            // Only compared with NULL: the guard must never dereference it.
            let previous = context.replace(std::ptr::dangling_mut());
            let outcome = query_state(&api);
            context.set(previous);
            outcome
        });
        assert!(matches!(outcome, Err(ErrorEspeak::Reentry)));
    }
}
