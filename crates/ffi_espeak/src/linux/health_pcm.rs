//! Synchronous sentinel discarded during engine preparation or recovery.
use std::sync::atomic::AtomicBool;

#[cfg(test)]
use super::ErrorEspeak;
use super::{EngineEspeak, ErrorHealthPcmEspeak, ResultSynthesis, State};

const SECONDS_MAXIMUM: u64 = 5;

pub(super) fn validate_value(current_status: State) -> Result<State, ErrorHealthPcmEspeak> {
    let mut engine = EngineEspeak::from_state(current_status);
    validate_engine(&mut engine)?;
    // MotorEspeak does not implement Drop: the C owner is returned without ending the cycle. On any
    // previous error, Estado is destroyed once inside the temporary.
    Ok(engine.current_status)
}

pub(super) fn validate_engine(engine: &mut EngineEspeak) -> Result<(), ErrorHealthPcmEspeak> {
    let mut probe = ProbePcm::new_instance(engine.frequency());
    let cancel = AtomicBool::new(false);
    let outcome = engine
        .synthesize(c"a", |block_segment| probe.receive(block_segment), &cancel)
        .map_err(|source_object| ErrorHealthPcmEspeak::Synthesis {
            source_object: Box::new(source_object),
        })?;
    probe.shut(outcome)
}

struct ProbePcm {
    quantity: u64,
    greatest: u64,
    no_null: bool,
    surpassed: bool,
}

impl ProbePcm {
    fn new_instance(frequency: u32) -> Self {
        Self {
            quantity: 0,
            greatest: u64::from(frequency) * SECONDS_MAXIMUM,
            no_null: false,
            surpassed: false,
        }
    }

    fn receive(&mut self, block_segment: &[i16]) -> bool {
        if self.surpassed {
            return false;
        }
        let following = u64::try_from(block_segment.len())
            .ok()
            .and_then(|quantity| self.quantity.checked_add(quantity))
            .filter(|quantity| *quantity <= self.greatest);
        let Some(quantity) = following else {
            self.surpassed = true;
            return false;
        };
        self.quantity = quantity;
        self.no_null |= block_segment
            .iter()
            .any(|demonstration| *demonstration != 0);
        // Finding a signal does not cancel: the backend must complete the synthesis.
        true
    }

    fn shut(self, outcome: ResultSynthesis) -> Result<(), ErrorHealthPcmEspeak> {
        if self.surpassed {
            return Err(ErrorHealthPcmEspeak::LimitSamples {
                greatest: self.greatest,
            });
        }
        if outcome != ResultSynthesis::Finished {
            return Err(ErrorHealthPcmEspeak::SynthesisNoFinished { outcome });
        }
        if self.quantity == 0 {
            return Err(ErrorHealthPcmEspeak::WithoutSamples);
        }
        if !self.no_null {
            return Err(ErrorHealthPcmEspeak::PcmSilent);
        }
        Ok(())
    }
}

#[cfg(test)]
mod test_suite;
