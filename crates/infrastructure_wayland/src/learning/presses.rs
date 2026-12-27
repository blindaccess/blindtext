//! Presses observed from a known initial rest, without inferring the physical state.

use crate::keyboard::EventKeyboard;

use super::CauseLearning;

const CAPACITY_PRESSURES: usize = 32;

#[derive(Debug, Default)]
pub(super) struct Pressures {
    codes: [u16; CAPACITY_PRESSURES],
}

impl Pressures {
    pub(super) fn keep_running(
        &mut self,
        input_event: EventKeyboard,
    ) -> Result<bool, CauseLearning> {
        if input_event.source_code == 0 {
            return Err(CauseLearning::CodeAbsent);
        }
        let existing_state = self
            .codes
            .iter()
            .position(|source_code| *source_code == input_event.source_code);
        if input_event.released_resource {
            if let Some(item_index) = existing_state {
                self.codes[item_index] = 0;
            }
            return Ok(false);
        }
        if existing_state.is_some() {
            return Ok(false);
        }
        let free = self.codes.iter_mut().find(|source_code| **source_code == 0);
        let Some(free) = free else {
            return Err(CauseLearning::CapacityPressures);
        };
        *free = input_event.source_code;
        Ok(true)
    }

    pub(super) fn in_idle(&self) -> bool {
        self.codes.iter().all(|source_code| *source_code == 0)
    }

    pub(super) fn restart_service(&mut self) {
        self.codes.fill(0);
    }
}
