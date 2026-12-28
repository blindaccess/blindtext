//! The misspelled word of the spelling window of Thunderbird, asked for when the mirror lacks it.

use domain::TextFixed;
use infrastructure_atspi::service::{RelatedNameState, RequestLabelAt, ServiceMirror};

use super::Destination;

/// The place of the word among the controls of its window.
pub(in super::super) const PLACE_OF_WORD: u32 = 1;
const WORD_BYTES: usize = 256;

pub(super) struct Typo {
    request: RequestLabelAt,
    word: TextFixed<WORD_BYTES>,
    pending: bool,
}

impl Typo {
    pub(super) fn new_item() -> Self {
        Self {
            request: RequestLabelAt::new_item(),
            word: TextFixed::new_item(),
            pending: false,
        }
    }

    pub(super) fn clear(&mut self) {
        self.word.clear();
    }

    pub(super) fn launch(&mut self, service: &mut ServiceMirror, window: &Destination) {
        self.pending = i32::try_from(PLACE_OF_WORD).is_ok_and(|place| {
            service
                .start_label_at(&mut self.request, window.reference(), place)
                .is_ok()
        });
    }

    pub(super) fn move_ahead(&mut self, service: &mut ServiceMirror) {
        if !self.pending {
            return;
        }
        match service.advance_label_at(&mut self.request, &mut self.word) {
            Ok(RelatedNameState::InProgress) => {}
            Ok(RelatedNameState::Completed) => self.pending = false,
            Ok(RelatedNameState::Unsuccessful) | Err(_) => {
                self.word.clear();
                self.cancel(service);
            }
        }
    }

    // Leave a word whose object may be private by now.
    pub(super) fn leave_private(&mut self, service: &ServiceMirror) {
        if !self.word.is_empty() && !service.is_label_public(&self.request) {
            self.word.clear();
        }
    }

    pub(super) fn cancel(&mut self, service: &mut ServiceMirror) {
        if self.pending {
            service.cancel_label_at(&mut self.request);
            self.pending = false;
        }
    }

    pub(super) const fn pending(&self) -> bool {
        self.pending
    }

    pub(super) fn word(&self) -> Option<&str> {
        Some(self.word.as_str().trim()).filter(|word| !word.is_empty())
    }
}
