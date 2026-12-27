//! A local transition is confirmed only with the valid state of the owning monitor.

use std::time::{Duration, Instant};

use domain::ReaderCommand;

use crate::keyboard::EventKeyboard;
use crate::{ProcessorShortcuts, StateControlKeyboard};

use super::presses::Pressures;
use super::{CauseLearning, DecisionLearning, StateLearning};

const ESCAPE: u32 = 0xff1b;
const INTERVAL_RENEWAL: Duration = Duration::from_secs(1);

#[derive(Debug)]
pub(super) struct CycleLearning {
    pub(super) current_status: StateLearning,
    pub(super) presses: Pressures,
    pub(super) release_scheduled: bool,
    pub(super) renew: Option<Instant>,
}

impl CycleLearning {
    pub(super) fn new_item() -> Self {
        Self {
            current_status: StateLearning::Normal,
            presses: Pressures::default(),
            release_scheduled: false,
            renew: None,
        }
    }

    pub(super) fn enter(&mut self) -> Result<(), CauseLearning> {
        if self.current_status != StateLearning::Normal {
            return Err(CauseLearning::TransitionInvalidates);
        }
        self.current_status = StateLearning::Requesting;
        self.release_scheduled = false;
        Ok(())
    }

    pub(super) fn request_output(&mut self) -> Result<(), CauseLearning> {
        match self.current_status {
            StateLearning::Requesting | StateLearning::ActiveState => {
                self.current_status = StateLearning::Exiting;
                Ok(())
            }
            StateLearning::Exiting => Ok(()),
            _ => Err(CauseLearning::TransitionInvalidates),
        }
    }

    fn decide(
        &mut self,
        input_event: EventKeyboard,
        new_instance: bool,
        reader_command: Option<ReaderCommand>,
    ) -> DecisionLearning {
        if self.current_status != StateLearning::ActiveState || !new_instance {
            return DecisionLearning::WithoutDescription;
        }
        if input_event.symbol == ESCAPE {
            self.current_status = StateLearning::Exiting;
            return DecisionLearning::OutputRequested;
        }
        DecisionLearning::Describe(reader_command)
    }

    pub(super) fn interpretar(
        &mut self,
        processor: &mut ProcessorShortcuts<'_>,
        input_event: EventKeyboard,
    ) -> Result<DecisionLearning, CauseLearning> {
        let new_instance = self.presses.keep_running(input_event)?;
        let solved_state = processor
            .execute_processing(input_event)
            .map_err(CauseLearning::Modifiers)?;
        Ok(self.decide(input_event, new_instance, solved_state.reader_command))
    }

    pub(super) fn must_release(&self) -> bool {
        self.current_status == StateLearning::Exiting
            && !self.release_scheduled
            && self.presses.in_idle()
    }

    pub(super) fn confirm(&mut self, control: StateControlKeyboard) {
        if control.capture_expired || control.capture.in_flight {
            return;
        }
        match self.current_status {
            StateLearning::Requesting if control.capture.confirmed_item && control.capture.goal => {
                self.current_status = StateLearning::ActiveState;
            }
            StateLearning::Exiting
                if self.release_scheduled
                    && !control.capture.confirmed_item
                    && !control.capture.goal =>
            {
                self.current_status = StateLearning::Normal;
                self.renew = None;
            }
            _ => {}
        }
    }

    pub(super) fn renew_now(&self, control: StateControlKeyboard, currently: Instant) -> bool {
        let active = control.capture.confirmed_item
            || control.in_flight == Some(crate::OperationControlKeyboard::CaptureTotal(true));
        active
            && self
                .renew
                .is_none_or(|upper_bound| currently >= upper_bound)
    }

    pub(super) fn renewed(&mut self, currently: Instant) -> Result<(), CauseLearning> {
        self.renew = Some(
            currently
                .checked_add(INTERVAL_RENEWAL)
                .ok_or(CauseLearning::TimeoutInvalid)?,
        );
        Ok(())
    }

    pub(super) fn fail_operation(&mut self, processor: &mut ProcessorShortcuts<'_>) {
        self.current_status = StateLearning::Failure;
        self.renew = None;
        self.presses.restart_service();
        processor.restart_service();
    }
}
