//! What the voice is doing.

use application_layer::voice_port::{VoiceMark, VoiceState};

use super::SpeechOutput;

impl VoiceState for SpeechOutput {
    fn active(&self) -> bool {
        self.active
    }

    fn sounds(&self) -> bool {
        self.active || self.producer.is_ahead()
    }

    fn is_asleep(&self) -> bool {
        self.silence.sleeping
    }

    fn accepts_terminal_output(&self) -> bool {
        !self.active && self.engine.without_activity()
    }

    fn last_order(&self) -> u64 {
        self.engine.last_order()
    }

    fn cause_of_order(&self, order: u64) -> u32 {
        self.causes.of_order(order)
    }

    fn mark_of_now(&self) -> Option<VoiceMark> {
        let mark = self.control_audio.current_item()?;
        Some(VoiceMark::new(mark.generation()))
    }

    fn voice_uncut(&self, mark: VoiceMark) -> bool {
        self.control_audio.is_generation_current(mark.generation())
    }
}
