//! Reconciliation with identities and descriptors that can be replaced in tests.

use super::contracts::{
    CauseErrorMonitorKeyboards, CauseProblemKeyboard, IdentifierKeyboard, KeyboardDetected,
    MAX_KEYBOARDS_DETECTED, ProblemDetectionKeyboards, ReportDetectionKeyboards,
    StateExplorationKeyboards, ValidityKeyboard,
};

pub(super) struct Observation<D, I> {
    pub item_index: u32,
    pub current_status: StatePolling<D, I>,
}

pub(super) enum StatePolling<D, I> {
    Keyboard { descriptor: D, identity: I },
    NoKeyboard,
    Uncertain(CauseProblemKeyboard),
}

struct Known<D, I> {
    search_query: KeyboardDetected,
    // Keeping the opening alive prevents this inode from being reused while it is being watched.
    _descriptor: D,
    identity: I,
}

pub(super) struct Inventory<D, I> {
    familiar: Vec<Known<D, I>>,
    last_generation: u64,
}

impl<D, I: Eq> Inventory<D, I> {
    pub fn new_item() -> Self {
        Self {
            familiar: Vec::new(),
            last_generation: 0,
        }
    }

    pub fn queries(&self) -> impl ExactSizeIterator<Item = &KeyboardDetected> {
        self.familiar.iter().map(|known| &known.search_query)
    }

    pub fn mark_uncertain(&mut self) {
        for known in &mut self.familiar {
            known.search_query.validity = ValidityKeyboard::Unsure;
        }
    }

    pub fn shut(&mut self) {
        self.familiar.clear();
    }

    pub fn reconcile(
        &mut self,
        observations: Vec<Observation<D, I>>,
        loss_changes: bool,
    ) -> Result<ReportDetectionKeyboards, CauseErrorMonitorKeyboards> {
        self.check_limits(&observations)?;
        let mut report = ReportDetectionKeyboards::blank();
        report.loss_changes = loss_changes;
        report.exploration = StateExplorationKeyboards::CompleteState;
        self.review_known(&observations, &mut report);
        for observation in observations {
            self.incorporate_observation(observation, &mut report);
        }
        self.familiar
            .sort_unstable_by_key(|known| known.search_query.identifier.item_index);
        Ok(report)
    }

    fn check_limits(
        &self,
        observations: &[Observation<D, I>],
    ) -> Result<(), CauseErrorMonitorKeyboards> {
        let new_items = observations
            .iter()
            .filter(|observation| self.requires_addition(observation))
            .count();
        let held_items = self
            .familiar
            .iter()
            .filter(|known| {
                observations
                    .iter()
                    .any(|observation| preserves(known, observation))
            })
            .count();
        if new_items + held_items > MAX_KEYBOARDS_DETECTED {
            return Err(CauseErrorMonitorKeyboards::LimitKeyboards);
        }
        let quantity = u64::try_from(new_items)
            .map_err(|_| CauseErrorMonitorKeyboards::GenerationsExhausted)?;
        self.last_generation
            .checked_add(quantity)
            .ok_or(CauseErrorMonitorKeyboards::GenerationsExhausted)?;
        Ok(())
    }

    fn requires_addition(&self, observation: &Observation<D, I>) -> bool {
        matches!(observation.current_status, StatePolling::Keyboard { .. })
            && !self
                .familiar
                .iter()
                .any(|known| preserves(known, observation))
    }

    fn review_known(
        &mut self,
        observations: &[Observation<D, I>],
        report: &mut ReportDetectionKeyboards,
    ) {
        let preceding = std::mem::take(&mut self.familiar);
        for mut known in preceding {
            let observation = observations
                .iter()
                .find(|observation| preserves(&known, observation));
            if let Some(observation) = observation {
                known.search_query.validity = match observation.current_status {
                    StatePolling::Uncertain(_) => ValidityKeyboard::Unsure,
                    _ => ValidityKeyboard::ConfirmedState,
                };
                self.familiar.push(known);
            } else {
                report.removals.push(known.search_query.identifier);
            }
        }
    }

    fn incorporate_observation(
        &mut self,
        observation: Observation<D, I>,
        report: &mut ReportDetectionKeyboards,
    ) {
        match observation.current_status {
            StatePolling::Keyboard {
                descriptor,
                identity,
            } => {
                if self
                    .familiar
                    .iter()
                    .any(|known| known.search_query.identifier.item_index == observation.item_index)
                {
                    return;
                }
                // comprobar_limites validated the full sum before mutating.
                self.last_generation += 1;
                let identifier = IdentifierKeyboard {
                    item_index: observation.item_index,
                    generation: self.last_generation,
                };
                self.familiar.push(Known {
                    search_query: KeyboardDetected {
                        identifier,
                        validity: ValidityKeyboard::ConfirmedState,
                    },
                    _descriptor: descriptor,
                    identity,
                });
                report.registrations.push(identifier);
            }
            StatePolling::Uncertain(cause) => {
                report.exploration = StateExplorationKeyboards::Unsure;
                report.problems.push(ProblemDetectionKeyboards {
                    item_index: observation.item_index,
                    cause,
                });
            }
            StatePolling::NoKeyboard => {}
        }
    }
}

fn preserves<D, I: Eq>(known: &Known<D, I>, observation: &Observation<D, I>) -> bool {
    if known.search_query.identifier.item_index != observation.item_index {
        return false;
    }
    match &observation.current_status {
        StatePolling::Keyboard { identity, .. } => known.identity == *identity,
        StatePolling::Uncertain(_) => true,
        StatePolling::NoKeyboard => false,
    }
}

#[cfg(test)]
#[path = "test_suite.rs"]
mod test_suite;
