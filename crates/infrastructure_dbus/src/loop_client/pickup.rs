//! Delivery of results to their owner without losing replies from other requests.

use concurrency::Reading;

use crate::ErrorLoop;
use crate::loop_channels::ResultLoop;
use crate::request_table::IdentifierRequest;

use super::{ClientLoop, RequestFinished};

/// What happened when collecting results.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pickup {
    /// How many finished requests were processed.
    pub completed_jobs: usize,
    /// The loop has ended. The deferred contexts can still collect their results.
    pub closed_item: bool,
}

impl ClientLoop {
    /// Whether the loop has ended, so no request can be sent.
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.orders.consumer_closed()
    }

    /// Collects all available results in the order they finished.
    pub fn gather(&mut self, execute_processing: impl FnMut(&RequestFinished<'_>)) -> Pickup {
        self.collect_if(|_| true, execute_processing)
    }

    /// Collects the requests of the accepted contexts. The others keep their slot and their order.
    /// The buffer is returned only after passing the result to `execute_processing`, or abandoning it.
    pub fn collect_if(
        &mut self,
        mut accepts: impl FnMut(u64) -> bool,
        mut execute_processing: impl FnMut(&RequestFinished<'_>),
    ) -> Pickup {
        self.cancel_owed();
        let mut completed_jobs = 0_usize;
        for _ in 0..self.deferred.len() {
            if let Some(outcome) = self.deferred.pop_front() {
                completed_jobs = completed_jobs.saturating_add(usize::from(self.dispatch(
                    outcome,
                    &mut accepts,
                    &mut execute_processing,
                )));
            }
        }
        loop {
            match self.results.receive() {
                Reading::Element(outcome) => {
                    completed_jobs = completed_jobs.saturating_add(usize::from(self.dispatch(
                        outcome,
                        &mut accepts,
                        &mut execute_processing,
                    )));
                }
                end_point => {
                    return Pickup {
                        completed_jobs,
                        closed_item: matches!(end_point, Reading::Disconnected),
                    };
                }
            }
        }
    }

    /// Withdraws the client's interest even if the order ring does not accept the cancellation. If
    /// the result is already deferred, it returns its buffer immediately.
    pub fn abandon(&mut self, identifier: IdentifierRequest) {
        let Some(item_index) = self.emitter.index_in_flight(identifier) else {
            return;
        };
        if let Some(slot_index) = self.slots.get_mut(item_index) {
            slot_index.abandoned = true;
        }
        if let Some(item_position) = self
            .deferred
            .iter()
            .position(|outcome| outcome.serial == identifier.serial())
            && let Some(outcome) = self.deferred.remove(item_position)
        {
            self.release_resource(outcome.serial, outcome.buffer_data);
            return;
        }
        if matches!(self.cancel(identifier), Err(ErrorLoop::CommandsFull))
            && let Some(slot_index) = self.slots.get_mut(item_index)
        {
            slot_index.owed_cancel = Some(identifier);
        }
    }

    fn dispatch(
        &mut self,
        outcome: ResultLoop,
        accepts: &mut impl FnMut(u64) -> bool,
        execute_processing: &mut impl FnMut(&RequestFinished<'_>),
    ) -> bool {
        let identifier = IdentifierRequest::from_serial(outcome.serial);
        let abandoned = self
            .emitter
            .index_in_flight(identifier)
            .and_then(|item_index| self.slots.get(item_index))
            .is_some_and(|slot_index| slot_index.abandoned);
        if abandoned {
            self.release_resource(outcome.serial, outcome.buffer_data);
            return false;
        }
        if !accepts(outcome.context) {
            // Deferring keeps the slot's loan to the request. The capacity of this queue is the
            // total number of slots, so nothing is allocated when deferring.
            self.deferred.push_back(outcome);
            return false;
        }
        execute_processing(&RequestFinished {
            serial: outcome.serial,
            order: outcome.order,
            context: outcome.context,
            end_point: outcome.end_point,
            bytes: outcome
                .buffer_data
                .get(..outcome.length)
                .unwrap_or_default(),
        });
        self.release_resource(outcome.serial, outcome.buffer_data);
        true
    }
}
