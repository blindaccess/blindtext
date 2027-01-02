//! Keeps the mirror up to date with the events for some seconds, and asks for the batches wanted.

use application_layer::queries::EventBatch;
use std::time::{Duration, Instant};

use domain::{AccessibleEvent, State};
use infrastructure_atspi::batch_events::BatchEvents;
use infrastructure_atspi::service::sort_batch;

use super::Outcome;
use super::batch_line::print_batch;
use super::effects::Effects;
use super::linux::Live;
use super::samples::BatchTally;
use crate::diagnostics::output_result::{Output, write_notice_bus};
use crate::diagnostics::steps::each_until_the_end;

/// how long it sleeps at most between checks.
const WAIT_MAXIMUM: Duration = Duration::from_millis(100);

/// How long the events are followed, and whether each focus asks for its batch.
pub(super) struct Watch {
    pub(super) seconds: u64,
    pub(super) focus: bool,
}

impl Watch {
    pub(super) fn apply(
        &self,
        output_result: &mut Output<'_>,
        live: &mut Live,
        batches_of_unknowns: &mut usize,
        effects: &mut Effects,
    ) -> Outcome {
        let upper_bound = Instant::now()
            .checked_add(Duration::from_secs(self.seconds))
            .unwrap_or_else(Instant::now);
        let mut verification_batch = BatchEvents::new();
        loop {
            // One batch in each turn: an application that never stops talking hides neither the end
            // nor the loss of the bus.
            let has_events = live.populate(&mut verification_batch) > 0;
            if has_events {
                let summary = sort_batch(live.service(), &mut verification_batch, |effect| {
                    effects.count_items(effect);
                });
                effects.voided += summary.voided;
                effects.filtered_items += summary.filtered_items;
                // an application that does not answer costs its whole deadline
                let is_over = || Ok(Instant::now() >= upper_bound);
                each_until_the_end(verification_batch.told(), is_over, |(event, _)| {
                    let counts = (&mut *batches_of_unknowns, &mut effects.batches);
                    self.ask_batch(output_result, live, counts, &event)
                })?;
            }
            let currently = Instant::now();
            // the voice that announces this belongs to f11; here it is only recorded
            if let Some(notice) = live.manage(currently) {
                write_notice_bus(output_result, notice)?;
                continue;
            }
            if currently >= upper_bound {
                return Ok(());
            }
            if !has_events {
                live.wait_until_ready(upper_bound.min(currently + WAIT_MAXIMUM));
            }
        }
    }

    // Ask for the batch of a focus, or of an object that the mirror does not know.
    fn ask_batch(
        &self,
        output_result: &mut Output<'_>,
        live: &mut Live,
        (batches_of_unknowns, batches): (&mut usize, &mut BatchTally),
        event: &AccessibleEvent<'_>,
    ) -> Outcome {
        let won_focus = event.turns(State::Focused, true);
        let object = event.source;
        let service = live.service();
        if !(self.focus && won_focus) {
            let mirror = service.mirror();
            let unknown = mirror.application_layer(object.sender).is_some()
                && mirror.id_of(object.sender, object.path).is_none();
            if *batches_of_unknowns == 0 || !unknown {
                return Ok(());
            }
            *batches_of_unknowns -= 1;
        }
        let place = (object.sender, object.path);
        batches.note(print_batch(output_result, service, place, 0)?);
        Ok(())
    }
}
