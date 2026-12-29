//! How much the voice may speak, and what it remembers of its orders.

use std::sync::Arc;
use std::time::Instant;

use application_layer::marks::NoticeFrame;
use application_layer::spoken_memory::Unheard;
use application_layer::voice_port::{QuietVoice, VoiceOrders};

use super::SpeechOutput;

impl QuietVoice for SpeechOutput {
    fn mute_audio(&mut self) {
        self.silence.other_reader = true;
    }

    fn unmute(&mut self) -> bool {
        std::mem::take(&mut self.silence.other_reader)
    }

    fn sleep(&mut self, is_asleep: bool) {
        self.silence.sleeping = is_asleep;
    }
}

impl VoiceOrders for SpeechOutput {
    fn assign_cause(&mut self, cause: u32) {
        self.causes.next = cause;
    }

    fn watch_first_sound(&mut self, notice: Arc<NoticeFrame>) {
        self.causes.watch(notice);
    }

    fn take_unheard(&mut self) -> Unheard {
        self.memory.take_unheard(Instant::now())
    }

    fn forget_unheard(&mut self) {
        self.memory.forget();
    }

    fn take_lost_setting(&mut self) -> bool {
        std::mem::replace(&mut self.owed.setting, false)
    }

    // A tone needs the output awake too.
    fn expects_sound(&mut self) -> bool {
        std::mem::take(&mut self.replaced) || self.active || self.tone.is_some()
    }
}
